from __future__ import annotations

import contextlib
import json
import os
import re
import shlex
import sqlite3
import subprocess
import sys
from functools import reduce
from pathlib import Path
from time import process_time
from uuid import UUID

import pytest

import pietto.cli as cli
from pietto import execution
from pietto.compiler import compile_sql
import _pietto_cli_public as cli_public
import _pietto_sql_check_project as projects
import _pietto_sql_emission_public as emission_public
from _pietto_semantic_join_asof import (
    CANONICAL,
    KEY,
    MYSQL_ASOF_PAGE,
    TIME,
    asof_query,
    project_contract,
)
from _pietto_sql_emission_document import MYSQL_HINT, mysql_hint

REPO_ROOT = Path(__file__).resolve().parents[1]
GOLDEN_INPUT = "tests/fixtures/postgres/join_mvp.pietto"
GOLDEN_SQL = "tests/fixtures/golden/emit_sql_join_mvp.sql"
# The same input through mysql.table, and its MySQL SQL.
MYSQL_GOLDEN_INPUT = "tests/fixtures/mysql/join_mvp.pietto"
MYSQL_GOLDEN_SQL = "tests/fixtures/golden/emit_mysql_join_mvp.sql"
DIALECTS = ("postgres", "mysql")
FULL_REFUSAL = (
    "PostgreSQL FULL JOIN {} needs an ON made only of equalities between Int "
    "fields of its two sides; Pietto does not rewrite other FULL JOIN conditions yet"
)
PENDING_FULL_REFUSAL = (
    "A SEMI or ANTI JOIN before FULL JOIN {} is not available in PostgreSQL "
    "emission yet"
)


def _for(dialect: str, postgresql: str) -> str:
    """The PostgreSQL SQL or message as MySQL spells it, for `dialect`, or the SQL as SQLite
    does, whose tables have no schema.

    MySQL quotes with backticks where PostgreSQL uses double quotes; these
    tests use no double quote inside a literal.
    """

    if dialect == "postgres":
        return postgresql
    if dialect == "sqlite":
        return postgresql.replace('"shop".', "").replace('"', "`")
    return postgresql.replace('"', "`").replace("PostgreSQL", "MySQL")


CUSTOMERS_FROM = 'FROM "shop"."customers" AS "customers"'
HAS_ORDERS = (
    'EXISTS (SELECT 1 FROM "shop"."orders" AS "o" '
    'WHERE "customers"."id" = "o"."customer_id")'
)
HAS_NO_BIG_ORDERS = (
    'NOT EXISTS (SELECT 1 FROM "shop"."orders" AS "o" '
    'WHERE ("customers"."id" = "o"."customer_id") AND ("o"."amount" > 100))'
)


def _both(tests: list[str]) -> str:
    return tests[0] if len(tests) == 1 else " AND ".join(f"({t})" for t in tests)


def _opaque(test: str) -> str:
    """A test in which PostgreSQL does not see that a row without a match fails it."""

    return f"CASE WHEN {test} THEN 1 ELSE 0 END <> 0"


def _key_test(dialect: str, one: str, other: str) -> str:
    """The equality of two keys. `~` after a Text key is MySQL's COLLATE, beside which each side has
    a second test that an index of its own collation answers."""
    test = f"{one} = {other}"
    if one.endswith("~") and dialect == "mysql":
        one, other = one.removesuffix("~"), other.removesuffix("~")
        test += f" AND {one} = UNHEX(HEX({other})) AND {other} = UNHEX(HEX({one}))"
    return test


def _latest_rows(
    dialect: str,
    kind: str,
    earlier: str,
    joined: str,
    keys: tuple[tuple[str, str], ...] = (
        ('"orders"."product_id"', '"price"."product_id"'),
    ),
    time: tuple[str, str] = ('"orders"."ordered_at"', '"price"."valid_from"'),
    time_type: str = "Timestamp",
    reach: bool = True,
    fields: tuple[str, ...] | None = None,
    on: tuple[str, ...] = (),
    once: bool = False,
    tested: str = "",
) -> str:
    """The FROM clause of an asof JOIN, and the WHERE of an inner one on PostgreSQL, which has a
    LEFT JOIN for either kind. `earlier` is its FROM and JOIN lines so far, whose
    `fields` the statement reads: an id, the keys and the time if not given. Each key and the
    time name the earlier field first, and `~` after a Text key is the COLLATE that MySQL
    compares it with. `on` holds the JOIN's own tests, that of the time last, the earlier field
    of each first if not given: only PostgreSQL has that one beside the latest time. MySQL,
    which looks rows up by plain columns, compares a Text key without the COLLATE too. Without
    `reach` the window runs over every joined row. `once` has PostgreSQL store the derived
    table, which it could else compute again for each row of another input. It stores the
    earlier rows too, which the window reads twice, where they have an `any`. `tested` are the tests
    of the keys that the second read has."""

    stored = dialect == "postgres" and "EXISTS" in earlier
    none = {"Timestamp": "DATETIME(6)", "Date": "DATE"}[time_type]
    first = f'{time[0].rpartition(".")[0]}."id"'
    fields = fields or (first, *(a.removesuffix("~") for a, _ in keys), time[0])
    ports = [f'"__pietto_asof_{at}"' for at in range(len(fields))]
    tests = [
        *(
            on
            or [*(_key_test(dialect, *key) for key in keys), f"{time[0]} >= {time[1]}"]
        )
    ]
    named = [f'"k{n}"' for n in range(1, len(keys) + 1)]
    marked = [
        (name, key.removesuffix("~"))
        for name, (_, key) in zip(named, keys, strict=True)
        if key.endswith("~") and dialect == "mysql"
    ]
    if dialect == "mysql":
        tests.pop()
    for field, port in zip(fields, ports, strict=True):
        tests = [test.replace(field, f'"__pietto_asof".{port}') for test in tests]
    tests += [f'"__pietto_asof".{name} = {key}' for name, key in marked]
    latest = f'{time[1]} = "__pietto_asof"."latest_t"'
    if (dialect, time_type) == ("mysql", "Timestamp"):
        latest += (
            f" AND CAST({time[1]} AS DATETIME(6))"
            ' = CAST("__pietto_asof"."latest_t" AS DATETIME(6))'
        )
    part = f"PARTITION BY {', '.join(named)} " if keys else ""
    bound = '"__pietto_reach"."__pietto_reach_{}"'
    grouped = named if stored else [key for key, _ in keys]
    latest_time = '"t"' if stored else time[0]
    pruned = [
        "INNER JOIN (",
        "SELECT "
        + ", ".join(
            [f'{key} AS "__pietto_reach_{n}"' for n, key in enumerate(grouped, 1)]
            + [f'MAX({latest_time}) AS "__pietto_reach_t"']
        ),
        'FROM "__pietto_asof"' if stored else earlier,
        *([f"WHERE {tested}"] if tested else []),
        *(["GROUP BY " + ", ".join(grouped)] if keys else []),
        ') AS "__pietto_reach" ON '
        + _both(
            [
                _key_test(dialect, key, bound.format(n) + "~" * key.endswith("~"))
                for n, (_, key) in enumerate(keys, 1)
            ]
            + [f"{time[1]} <= {bound.format('t')}"]
        ),
    ]
    own = [f"{field} AS {port}" for field, port in zip(fields, ports, strict=True)]
    own += [f"{key} AS {name}" for (key, _), name in zip(keys, named, strict=True)]
    own += [f'{time[0]} AS "t"']
    if dialect == "postgres":
        first, later = '"__pietto_earlier"', '"__pietto_later"'
        computed = ["SELECT " + ", ".join(own), earlier]
        rows = [
            *(['WITH "__pietto_asof" AS MATERIALIZED (', *computed, ")"] * stored),
            "SELECT "
            + ", ".join(
                ports
                + [
                    f"COALESCE({first}.{name}, {later}.{name}) AS {name}"
                    for name in [*named, '"t"']
                ]
                + [
                    f'{later}."t" AS "latest_t"',
                    f'COALESCE({later}."side", 1) AS "side"',
                ]
            ),
            *([] if stored else ["FROM (", *computed]),
            f'FROM "__pietto_asof" AS {first}' if stored else f") AS {first}",
            "FULL JOIN (",
            "SELECT "
            + ", ".join(
                [f"{key} AS {name}" for (_, key), name in zip(keys, named, strict=True)]
                + [f'{time[1]} AS "t"']
            )
            + f', CASE WHEN {time[1]} = {time[1]} THEN 0 ELSE 1 END AS "side"',
            f"FROM {joined}",
            f") AS {later} ON "
            + "".join(f"{first}.{name} = {later}.{name} AND " for name in named)
            + f'{first}."t" = {later}."t" AND CASE WHEN {first}."t" = {first}."t"'
            f' THEN 1 ELSE 0 END = {later}."side"',
        ]
    else:
        rows = [
            "SELECT "
            + ", ".join([*own, f'CAST(NULL AS {none}) AS "latest_t"', '1 AS "side"']),
            earlier,
            "UNION ALL",
            "SELECT "
            + ", ".join(
                ["NULL"] * len(ports) + [key for _, key in keys] + [time[1]] * 2
            )
            + ", 0",
            f"FROM {joined}",
        ]
    held = [*ports, *(name for name, _ in marked)]
    lines = [
        "FROM (",
        "SELECT " + ", ".join([*held, '"latest_t"']),
        "FROM (",
        "SELECT "
        + ", ".join([*held, '"side"'])
        + f', MAX("latest_t") OVER ({part}ORDER BY "t", "side"'
        ' ROWS UNBOUNDED PRECEDING) AS "latest_t"',
        "FROM (",
        *(rows[:-1] if dialect == "postgres" else rows),
        *(pruned if reach else []),
        *(rows[-1:] if dialect == "postgres" else []),
        ') AS "__pietto_times"',
        ') AS "__pietto_rows"',
        'WHERE "side" <> 0',
        ') AS "__pietto_asof"',
        f"{'LEFT' if dialect == 'postgres' else kind.upper()} JOIN {joined}"
        " ON " + reduce(lambda a, b: f"({a}) AND ({b})", [*tests, latest]),
    ]
    if once and dialect == "postgres":
        lines[-2:-2] = [")", 'SELECT * FROM "__pietto_asof"']
        lines.insert(1, 'WITH "__pietto_asof" AS MATERIALIZED (')
    if kind == "inner" and dialect == "postgres":
        lines.append("WHERE " + _opaque(f"{time[1]} IS NOT NULL"))
    collate = " COLLATE utf8mb4_0900_bin" if dialect == "mysql" else ""
    return _for(dialect, "\n".join(lines)).replace("~", collate)


def _sqlite_latest_rows(
    kind: str,
    earlier: str,
    joined: str,
    keys: tuple[tuple[str, str], ...] = (
        ('"orders"."product_id"', '"price"."product_id"'),
    ),
    time: tuple[str, str] = ('"orders"."ordered_at"', '"price"."valid_from"'),
) -> str:
    """The FROM clause of an asof JOIN on SQLite: `earlier`, and a derived table with the window
    over the keys and times of both sides and the joined rows of each latest time."""

    keys = tuple((a.removesuffix("~"), b.removesuffix("~")) for a, b in keys)
    times, reached, latest = (f'"__pietto_{n}".' for n in ("times", "reach", "latest"))
    named = [(f'"k{n}"', *key) for n, key in enumerate(keys, 1)]
    not_null = _both([f"{a} IS NOT NULL" for a, _ in (*keys, time)])
    part = ", ".join(f"{times}{k}" for k, _, _ in named)
    moment, known = time[0], [f"WHERE {not_null}"]
    if kind == "left":
        known = []
        if keys:
            present = _both([f"{a} IS NOT NULL" for a, _ in keys])
            moment = f"CASE WHEN {present} THEN {moment} END"
    pruned = [
        "INNER JOIN (",
        "SELECT "
        + ", ".join([f"{a} AS {k}" for k, a, _ in named] + [f'MAX({time[0]}) AS "t"']),
        earlier,
        f"WHERE {not_null}",
        *(["GROUP BY " + ", ".join(a for _, a, _ in named)] if named else []),
        ') AS "__pietto_reach" ON '
        + _both(
            [f"{b} = {reached}{k}" for k, _, b in named]
            + [f'{time[1]} <= {reached}"t"']
        ),
    ]
    name = joined.rpartition(" AS ")[2]
    joined_fields = sorted(b.split(".")[1] for _, b in (*keys, time))
    read = ", ".join(f"{name}.{field} AS {field}" for field in joined_fields)
    given = [(k, a) for k, a, _ in named] + [('"t"', moment)]
    lines = [
        earlier,
        # One row where SQLite expects eight.
        "CROSS JOIN (SELECT 1 FROM (VALUES (1), (1), (1), (1), (1), (1), (1), (1)) LIMIT 1 + 0)",
        "CROSS JOIN (",
        f"SELECT {read}, " + ", ".join(f"{latest}{k} AS {k}" for k, _ in given),
        "FROM (",
        "SELECT "
        + ", ".join(
            [f"{times}{c} AS {c}" for c in [*(k for k, _, _ in named), '"t"', '"side"']]
        )
        + f', MAX({times}"latest_t") OVER ({"PARTITION BY " + part + " " if part else ""}'
        f'ORDER BY {times}"t", {times}"side" '
        'ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) AS "latest_t"',
        "FROM (",
        "SELECT DISTINCT "
        + ", ".join(
            [f"{a} AS {k}" for k, a, _ in named]
            + [f'{moment} AS "t"', 'CAST(NULL AS TEXT) AS "latest_t"', '1 AS "side"']
        ),
        earlier,
        *known,
        "UNION ALL",
        "SELECT "
        + ", ".join(
            [f"{b} AS {k}" for k, _, b in named]
            + [f'{time[1]} AS "t"', f'{time[1]} AS "latest_t"', '0 AS "side"']
        ),
        f"FROM {joined}",
        *pruned,
        ') AS "__pietto_times"',
        ') AS "__pietto_latest"',
        f"{'LEFT' if kind == 'left' else 'CROSS'} JOIN (",
        f"SELECT {read}",
        f"FROM {joined}",
        *pruned,
        "LIMIT -1",
        f") AS {name} ON "
        + _both(
            [f"{b} = {latest}{k}" for k, _, b in named]
            + [f'{time[1]} = {latest}"latest_t"']
        ),
        f'WHERE {latest}"side" <> 0',
        "LIMIT -1",
        f") AS {name} ON " + _both([f"{name}.{k} IS {a}" for k, a in given]),
    ]
    return _for("sqlite", "\n".join(lines))


@pytest.mark.parametrize("kind", ["left", "inner"])
@pytest.mark.parametrize("dialect", DIALECTS)
def test_swapped_asof_tests_keep_the_latest_matching_price(
    tmp_path: Path, kind: str, dialect: str
) -> None:
    root = cli_public.project(tmp_path, {"contract.json": project_contract(dialect)})
    for key in (KEY, "price.product_id == orders.product_id"):
        for time in (TIME, "price.valid_from <= orders.ordered_at"):
            source = (
                CANONICAL.replace("postgres.table", f"{dialect}.table")
                .replace("asof left", f"asof {kind}")
                .replace(KEY, key)
                .replace(TIME, time)
            )
            single = cli_public.emit_sql(
                root, source, dialect, "--check-mode", "strict"
            )
            assert single.code == 0, single.err
            on = (key.replace(" == ", " = "), time)
            rows = _latest_rows(
                dialect,
                kind,
                'FROM "shop"."orders" AS "orders"',
                '"shop"."prices" AS "price"',
                on=tuple(re.sub(r"(\w+)\.(\w+)", r'"\1"."\2"', side) for side in on),
            )
            assert single.text.endswith(f"\n{rows};\n")

            sql = _asof_project(root, dialect)
            # The window reads the keys and times, whichever side a test writes first.
            assert _for(dialect, _asof_form(_ASOF_KEYED[dialect], dialect, kind)) in sql


def _asof_document(
    root: Path, dialect: str, *options: str, decoded: bool = True
) -> bytes:
    """The emission document of the query `order_prices` of the project at `root`."""

    project = cli_public.run(
        "emit-sql",
        "--project",
        root,
        "--module",
        "main.pietto",
        "--kind",
        "query",
        "--name",
        "order_prices",
        "--dialect",
        dialect,
        "--emission-contract",
        "contract.json",
        "--format",
        "json",
        *options,
    )
    assert project.code == 0, project.out
    if decoded:
        emission_public.decode_public(project.out)
    return project.out


def _asof_project(root: Path, dialect: str) -> str:
    return json.loads(_asof_document(root, dialect))["sql"]


# The rows of the window of an asof JOIN over `orders` and `prices`: the orders and the prices that
# one of them can choose, in one relation. PostgreSQL knows nothing of the columns of a UNION ALL, so
# there it is a FULL JOIN on a condition that no two rows pass. The key in it tells PostgreSQL how few
# rows share a time.
_ASOF_CHOOSABLE = (
    'FROM "shop"."prices" AS "x" INNER JOIN (SELECT "e"."product_id" AS "k0", '
    'MAX("e"."ordered_at") AS "hi" FROM "shop"."orders" AS "e" '
    'GROUP BY "e"."product_id") AS "lb" ON "x"."product_id" = "lb"."k0" '
    'AND "x"."valid_from" <= "lb"."hi")'
)
_ASOF_ROWS = {
    "mysql": (
        '"m0"."product_id" AS "k0", "m0"."ordered_at" AS "t", '
        'CAST(NULL AS DATETIME(6)) AS "rt", 1 AS "side" FROM "shop"."orders" AS "m0" '
        'UNION ALL SELECT NULL, NULL, NULL, "x"."product_id", "x"."valid_from", '
        '"x"."valid_from", 0 ' + _ASOF_CHOOSABLE
    ),
    "postgres": (
        '"m0"."product_id" AS "e0", COALESCE("m0"."product_id", "j"."k0") AS "k0", '
        'COALESCE("m0"."ordered_at", "j"."t") AS "t", "j"."t" AS "rt", '
        'COALESCE("j"."side", 1) AS "side" FROM "shop"."orders" AS "m0" '
        'FULL JOIN (SELECT "x"."product_id" AS "k0", "x"."valid_from" AS "t", '
        'CASE WHEN "x"."valid_from" = "x"."valid_from" THEN 0 ELSE 1 END AS "side" '
        + _ASOF_CHOOSABLE
        + ' AS "j" ON "m0"."product_id" = "j"."k0" AND "m0"."ordered_at" = "j"."t" AND '
        'CASE WHEN "m0"."ordered_at" = "m0"."ordered_at" THEN 1 ELSE 0 END = "j"."side")'
    ),
}
# The SELECT of that JOIN, on keys and without. PostgreSQL has no statistics for the key of both
# sides, so its last JOIN reads the orders' own.
_ASOF_KEYED = {
    dialect: (
        'SELECT "w"."c0" AS "c0", "w"."c1" AS "c1", "w"."c2" AS "c2", '
        '"m1"."product_id" AS "c3", "m1"."valid_from" AS "c4", "m1"."amount_cents" AS "c5" '
        f'FROM (SELECT "u"."c0", "u"."c1", "u"."c2", "u"."{key}", "u"."t", "u"."side", '
        'MAX("u"."rt") OVER (PARTITION BY "u"."k0" ORDER BY "u"."t", "u"."side" '
        'ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) AS "best" FROM ('
        'SELECT "m0"."id" AS "c0", "m0"."product_id" AS "c1", "m0"."ordered_at" AS "c2", '
        + _ASOF_ROWS[dialect]
        + ' AS "u") AS "w" '
        '{kind} JOIN "shop"."prices" AS "m1" ON "m1"."product_id" = "w"."'
        + key
        + '" AND "m1"."valid_from" = "w"."best" AND "w"."t" IS NOT NULL '
        'WHERE "w"."side" <> 0{once})'
    )
    for dialect, key in (("mysql", "k0"), ("postgres", "e0"))
}
_ASOF_UNKEYED = {
    dialect: re.sub(
        r'PARTITION BY "u"\."k0" | GROUP BY "e"\."product_id"|"u"\."[ke]0", '
        r'|"\w+"\."product_id" = "\w+"\."[ke]0" AND |COALESCE\("m0"\."product_id", "j"\."k0"\) AS "k0", '
        r'|"\w+"\."product_id" AS "[ke]0", |"x"\."product_id", ',
        "",
        form,
    )
    for dialect, form in _ASOF_KEYED.items()
}


# What PostgreSQL has where no JOIN and no test reads the asof JOIN, so that it computes the window
# once: a LEFT JOIN of either kind, with a test of the match where it is INNER, and no later test
# inside, for OFFSET 0.
_ASOF_MATCH = ' AND CASE WHEN "m1"."valid_from" IS NULL THEN 0 ELSE 1 END <> 0'


def _asof_form(
    form: str, dialect: str, kind: str, read: tuple[int, ...] = (0, 5)
) -> str:
    """The form with only the columns of `read`, those that the rest of the statement reads."""
    for n in {*range(6)} - {*read}:
        form = re.sub(rf'"\w+"\."\w+" AS "c{n}", |"u"\."c{n}", ', "", form)
    form = form.replace("NULL, " * 3, "NULL, " * sum(n < 3 for n in read))
    if 5 not in read:
        form = form.replace(', "m1"."amount_cents" AS "c5"', "")
    if dialect == "mysql":
        return form.format(kind=kind.upper(), once="")
    once = (_ASOF_MATCH if kind == "inner" else "") + " OFFSET 0"
    return form.format(kind="LEFT", once=once)


def _asof_plainly(form: str) -> str:
    """The form with a Text key compared without the COLLATE too, for MySQL to look rows up by."""
    key = r'("m1"\."product_id") COLLATE \S+ = ("w"\."k0") COLLATE \S+'
    return re.sub(key, r"\g<0> AND \2 = \1", form)


def _asof_text_contract(dialect: str, collation: str) -> str:
    """The contract with `product_id` a Text column of `collation`."""

    contract = json.loads(project_contract(dialect))
    postgres = dialect == "postgres"
    for source in contract["sources"]:
        for field in source["fields"]:
            if field["name"] == "product_id":
                field["representation"] = {
                    "storage": {"kind": "pg_text"}
                    if postgres
                    else {"kind": "my_varchar", "length": 64},
                    "nullable": False,
                    "domain": {
                        "kind": "text",
                        "max_characters": 64,
                        "encoding": "UTF8" if postgres else "utf8mb4",
                        "collation": collation,
                        "padding": "NO PAD",
                    },
                }
    return json.dumps(contract)


@pytest.mark.parametrize("keyed", ["Int", "Text", None])
@pytest.mark.parametrize("kind", ["left", "inner"])
@pytest.mark.parametrize("dialect", DIALECTS)
def test_a_project_asof_join_finds_the_latest_rows_with_one_window(
    tmp_path: Path, dialect: str, kind: str, keyed: str | None
) -> None:
    source = CANONICAL.replace("postgres.table", f"{dialect}.table").replace(
        "asof left", f"asof {kind}"
    )
    contract, form = project_contract(dialect), _ASOF_KEYED[dialect]
    if keyed is None:
        form = _ASOF_UNKEYED[dialect]
        source = source.replace(f"{KEY} and ", "").replace(
            "unique(product_id, valid_from)", "unique(valid_from)"
        )
    if keyed == "Text":
        source = source.replace("product_id: Int", "product_id: Text")
        contract = _asof_text_contract(
            dialect, "C" if dialect == "postgres" else "utf8mb4_0900_bin"
        )
    root = cli_public.project(tmp_path, {"contract.json": contract})
    (root / "main.pietto").write_text(source, encoding="utf-8")
    assert _for(dialect, _asof_form(form, dialect, kind)) in _asof_project(
        root, dialect
    )


@pytest.mark.parametrize(
    "key, order, count",
    [
        ("id", "orders.id", 1),
        ("id", "order_id desc", 20),
        ("product_id, id", "orders.product_id, orders.id desc", 1000),
    ],
)
def test_a_mysql_project_takes_the_first_matching_orders_before_the_asof_window(
    tmp_path: Path, key: str, order: str, count: int
) -> None:
    source = MYSQL_ASOF_PAGE.replace("unique(id)", f"unique({key})").replace(
        TIME, "price.valid_from <= orders.ordered_at"
    )
    source += f"    order by {order}\n    limit {count}\n"
    root = cli_public.project(tmp_path, {"contract.json": project_contract("mysql")})
    (root / "main.pietto").write_text(source, encoding="utf-8")
    text = _asof_document(root, "mysql")
    sql = json.loads(text)["sql"]
    page, window = sql.split(" UNION ALL SELECT ")
    assert "MIN(`y`.`valid_from`)" in page
    # A few orders need no group of each other product.
    assert (
        " FROM `shop`.`prices` AS `y` WHERE EXISTS (SELECT 1 FROM `shop`.`orders` AS `e`"
        " WHERE `e`.`product_id` = `y`.`product_id`) GROUP BY `y`.`product_id`)" in page
    )
    assert "`m0`.`ordered_at` >= `lb`.`lo`" in page
    keys = "`m0`.`product_id` ASC, " if "," in order else ""
    direction = "DESC" if order.endswith("desc") else "ASC"
    assert page.endswith(f" ORDER BY {keys}`m0`.`id` {direction} LIMIT {count})")
    assert "`m1`.`valid_from` = `w`.`best`" in window
    assert window.endswith(f" {direction} LIMIT {count}")
    for old, new in [
        (b"MIN(", b"MAX("),
        (b"`e`.`product_id` = `y`", b"`e`.`product_id` < `y`"),
        (b" >= ", b" >  "),
        (f" LIMIT {count})".encode(), f" LIMIT {count + 1})".encode()),
    ]:
        with pytest.raises(ValueError):
            emission_public.decode_public(text.replace(old, new, 1))


@pytest.mark.parametrize(
    "test, amount, order, count",
    [
        ("", "price.amount_cents", "orders.id", 1001),
        ("", "price.amount_cents", "price.amount_cents, orders.id", 20),
        ("", "price.amount_cents + 1", "orders.id", 20),
        ("where price.amount_cents > 0", "price.amount_cents", "orders.id", 20),
        ("where orders.id + 1 > 0", "price.amount_cents", "orders.id", 20),
    ],
)
def test_a_mysql_project_keeps_the_whole_asof_window_for_a_late_page(
    tmp_path: Path, test: str, amount: str, order: str, count: int
) -> None:
    source = (
        MYSQL_ASOF_PAGE.replace("    select ", f"    {test}\n    select ").replace(
            "price_cents = price.amount_cents", f"price_cents = {amount}"
        )
        + f"    order by {order}\n    limit {count}\n"
    )
    root = cli_public.project(tmp_path, {"contract.json": project_contract("mysql")})
    (root / "main.pietto").write_text(source, encoding="utf-8")
    sql = _asof_project(root, "mysql")
    assert "MIN(" not in sql and sql.count(" LIMIT ") == 1


def test_a_mysql_asof_page_needs_a_key_of_the_earlier_table(tmp_path: Path) -> None:
    # Every selected column is ordered, but two different orders can share that id.
    source = (
        MYSQL_ASOF_PAGE.replace("unique(id)", "unique(product_id, id)").replace(
            ", price_cents = price.amount_cents", ""
        )
        + "    order by orders.id\n    limit 20\n"
    )
    root = cli_public.project(tmp_path, {"contract.json": project_contract("mysql")})
    (root / "main.pietto").write_text(source, encoding="utf-8")
    sql = _asof_project(root, "mysql")
    assert "MIN(" not in sql and sql.count(" LIMIT ") == 1


@pytest.mark.parametrize("nullable", [False, True])
def test_an_asof_order_keeps_the_authored_null_placement(
    tmp_path: Path, nullable: bool
) -> None:
    source = MYSQL_ASOF_PAGE
    contract = json.loads(project_contract("mysql"))
    key = "orders.product_id"
    if nullable:
        source = source.replace("amount_cents: Int", "amount_cents: Int | None")
        contract["sources"][1]["fields"][2]["representation"]["nullable"] = True
        key = "price.amount_cents"
    source += f"    order by {key} desc nulls first, orders.id\n    limit 20\n"
    root = cli_public.project(tmp_path, {"contract.json": json.dumps(contract)})
    (root / "main.pietto").write_text(source, encoding="utf-8")
    text = _asof_document(root, "mysql")
    document = json.loads(text)
    assert ("MIN(" in document["sql"]) == (not nullable)
    item = next(r for r in document["requirements"] if r["kind"] == "order_item")
    evidence = item["evidence"][0]
    assert evidence["nulls"] == "first"
    evidence["nulls"] = "last" if nullable else "unknown"
    with pytest.raises(ValueError):
        emission_public.decode_public(json.dumps(document).encode())


@pytest.mark.parametrize("dialect", DIALECTS)
def test_a_project_keeps_a_test_that_can_fail_above_an_asof_join(
    tmp_path: Path, dialect: str
) -> None:
    """MySQL joins the later relation in the SELECT that it merges with the readers, so a window
    that nothing reads keeps their division above the JOIN. PostgreSQL computes the JOIN apart."""
    priced = (
        CANONICAL.replace("postgres.table", f"{dialect}.table")
        .replace("asof left", "asof inner")
        .replace("query order_prices", "table priced")
    )
    root = cli_public.project(tmp_path, {"contract.json": project_contract(dialect)})
    (root / "main.pietto").write_text(
        f"{priced}\ntable shares:\n    from priced\n    select:\n        order_id\n"
        "        share = 100 / price_cents\n"
        "        place = rank() window(order by order_id)\n\n"
        "query order_prices:\n    from shares\n    where share > 5\n    select order_id\n"
    )
    sql = _asof_project(root, dialect)
    assert ("OVER (ORDER BY " in sql) == (dialect == "mysql"), sql


@pytest.mark.parametrize("kind", ["left", "inner"])
@pytest.mark.parametrize("dialect", DIALECTS)
def test_a_project_totals_an_earlier_field_after_an_asof_join(
    tmp_path: Path, dialect: str, kind: str
) -> None:
    """The groups read the JOIN that the same query without an aggregate reads, and the
    compiled query proves the one latest row again from its own records."""
    source = CANONICAL.replace("postgres.table", f"{dialect}.table").replace(
        "asof left", f"asof {kind}"
    )
    body, _ = source.rsplit("    select ", 1)
    files = {
        "contract.json": project_contract(dialect),
        "main.pietto": body + "    group by orders.product_id\n"
        "    select product_id = orders.product_id, mean = avg(orders.id), total = sum(orders.id)\n",
    }
    root = cli_public.project(tmp_path, files)
    sql = _asof_project(root, dialect)
    form = _asof_form(_ASOF_KEYED[dialect], dialect, kind, (0, 1))
    number = "pg_catalog.float8" if dialect == "postgres" else "DOUBLE"
    groups = (
        f', "p1" AS (SELECT "t0"."c1" AS "c0", AVG(CAST("t0"."c0" AS {number}))'
        ' AS "c1", '
    )
    read, total = sql.split("SUM(", 1)
    assert _for(dialect, form + groups) in read, sql
    assert (
        _for(dialect, ' AS "c2" FROM "p0" AS "t0" GROUP BY "t0"."c1") SELECT ') in total
    )
    query = execution.compile_query(
        root,
        module="main.pietto",
        kind="query",
        name="order_prices",
        dialect=dialect,
        emission_contract="contract.json",
    )
    assert query.emission is not None
    assert json.loads(query.emission)["sql"] == sql


@pytest.mark.parametrize("dialect", DIALECTS)
def test_a_project_asof_join_compares_a_text_key_by_its_bytes(
    tmp_path: Path, dialect: str
) -> None:
    """Each key of a column with another collation enters the window under the binary one, which
    the window's own names then have; MySQL writes it on both sides of an equality besides."""
    mysql = dialect == "mysql"
    contract = _asof_text_contract(
        dialect, "utf8mb4_0900_ai_ci" if mysql else "en_US.utf8"
    )
    root = cli_public.project(tmp_path, {"contract.json": contract})
    source = CANONICAL.replace("postgres.table", f"{dialect}.table")
    source = source.replace("product_id: Int", "product_id: Text")
    (root / "main.pietto").write_text(source, encoding="utf-8")
    run = cli_public.run(
        *("emit-sql", "--project", root, "--module", "main.pietto"),
        *("--kind", "query", "--name", "order_prices", "--dialect", dialect),
        *("--emission-contract", "contract.json", "--format", "json"),
    )
    assert run.code == 0, run.out
    names = r'"product_id"(?! AS "c)' + (r'|"(?:lb|w)"\."k0"' if mysql else "")
    form = re.sub(names, r'\g<0> COLLATE "C"', _ASOF_KEYED[dialect])
    form = _asof_plainly(form) if mysql else form
    written = _for(dialect, _asof_form(form, dialect, "left"))
    assert written.replace("`C`", "utf8mb4_0900_bin") in run.json["sql"]


@pytest.mark.parametrize("dialect", DIALECTS)
def test_the_replay_refuses_another_asof_window(tmp_path: Path, dialect: str) -> None:
    root = cli_public.project(tmp_path, {"contract.json": project_contract(dialect)})
    source = CANONICAL.replace("postgres.table", f"{dialect}.table")
    source = source.replace("asof left", "asof inner")
    (root / "main.pietto").write_text(source, encoding="utf-8")
    text = _asof_document(root, dialect)
    postgres = [
        (" <> 0 AND CASE", " <> 1 AND CASE"),
        ("IS NULL THEN 0 ELSE 1", "IS NULL THEN 1 ELSE 1"),
        ('WHEN "m1"."valid_from" IS', 'WHEN "m1"."product_id" IS'),
        (" OFFSET 0)", " OFFSET 1)"),
        ('"p0" AS (SELECT', '"p0" AS MATERIALIZED (SELECT'),
        ("THEN 0 ELSE 1 END AS", "THEN 1 ELSE 0 END AS"),
        ("THEN 1 ELSE 0 END =", "THEN 0 ELSE 1 END ="),
        ('"t" AND CASE', '"t" OR CASE'),
        ('"m0"."product_id" = "j"."k0" AND ', ""),
        ('"m1"."product_id" = "w"."e0"', '"m1"."product_id" = "w"."k0"'),
        ('"j"."side", 1)', '"j"."side", 0)'),
        (" FULL JOIN (", " LEFT JOIN ("),
    ]
    mysql = [
        ('"side" <> 0)', '"side" <> 1)'),
        ('"valid_from", 0 FROM', '"valid_from", 1 FROM'),
    ]
    for old, new in (
        *(postgres if dialect == "postgres" else mysql),
        ('ORDER BY "u"."t", "u"."side"', 'ORDER BY "u"."t", "u"."best"'),
        ('"valid_from" <= "lb"', '"valid_from" >= "lb"'),
        ('"m1"."product_id" = "w"', '"m1"."product_id" < "w"'),
        ('"w"."t" IS NOT', '"w"."k" IS NOT'),
        ('"w"."c0" AS "c0"', '"w"."k0" AS "c0"'),
    ):
        old, new = (
            json.dumps(_for(dialect, part))[1:-1].encode() for part in (old, new)
        )
        assert text.count(old) == 1
        with pytest.raises(ValueError):
            emission_public.decode_public(text.replace(old, new))


def _asof_read(root: Path, dialect: str, relation: str, tail: str = "") -> str:
    """The SQL of the asof JOIN over the rows of the table `first`, which `relation` declares."""

    asof = CANONICAL[CANONICAL.index("    let price") :]
    asof = asof.replace("orders.", "first.").replace(
        "    select ", f"{tail}    select "
    )
    source = CANONICAL[: CANONICAL.index("query order_prices")]
    source = source.replace(
        "    id: Int\n", "    id: Int\n    order_key = unique(id)\n"
    )
    source += f"table first:\n    from orders\n{relation}"
    source += f"query order_prices:\n    from first\n{asof}"
    (root / "main.pietto").write_text(
        source.replace("postgres.table", f"{dialect}.table"), encoding="utf-8"
    )
    return _asof_project(root, dialect)


# Earlier relations that MySQL keeps in one temporary table, and one that it merges into its
# readers.
_ASOF_EARLIER = {
    "numbered": "    select:\n        id\n        product_id\n        ordered_at\n"
    "        n = row_number() window(partition by product_id order by id)\n"
    "    qualify:\n        n == 1\n",
    "grouped": "    group by product_id, ordered_at\n    select:\n"
    "        id = count()\n        product_id\n        ordered_at\n",
    "distinct": "    select distinct:\n        id\n        product_id\n        ordered_at\n",
    "limited": "    select id, product_id, ordered_at\n    order by id\n    limit 5\n",
    "filtered": "    where id > 3\n    select id, product_id, ordered_at\n",
    "computed": "    where id > 3\n    select:\n        id\n        product_id = product_id + 0\n"
    "        ordered_at\n",
    "joined": "    let line = orders\n    inner join line on orders.id == line.id\n"
    "    select:\n        id = orders.id\n        product_id = line.product_id\n"
    "        ordered_at = orders.ordered_at\n",
}


@pytest.mark.parametrize("again", [False, True])
@pytest.mark.parametrize("earlier", _ASOF_EARLIER)
@pytest.mark.parametrize("dialect", DIALECTS)
def test_an_asof_join_over_a_stored_relation_has_the_window(
    tmp_path: Path, dialect: str, earlier: str, again: bool
) -> None:
    """The window reads the earlier relation twice, once for the last time of each key."""

    root = cli_public.project(tmp_path, {"contract.json": project_contract(dialect)})
    other = (
        "    let other = first\n    left join other on other.id == first.product_id\n"
    )
    sql = _asof_read(root, dialect, _ASOF_EARLIER[earlier], other if again else "")
    assert sql.count(" OVER (PARTITION BY ") == (2 if earlier == "numbered" else 1)
    assert "EXISTS" not in sql
    assert _for(dialect, 'AS "lb"') in sql


@pytest.mark.parametrize(
    "earlier, held",
    [
        ("    where product_id == 7\n", "({} = CAST(7 AS pg_catalog.int8))"),
        ("    where 7 < product_id\n", "(CAST(7 AS pg_catalog.int8) < {})"),
        (
            "    where 7 <= product_id <= 9\n",
            "({} BETWEEN CAST(7 AS pg_catalog.int8) AND CAST(9 AS pg_catalog.int8))",
        ),
        (
            "    where product_id in (7, 8) and id > 3\n",
            "({} IN (CAST(7 AS pg_catalog.int8), CAST(8 AS pg_catalog.int8)))",
        ),
        (
            "    let line = orders\n"
            "    inner join line on orders.id == line.id and line.product_id == 7\n"
            "    where line.product_id != 8\n",
            "({} <> CAST(8 AS pg_catalog.int8)) AND ({} = CAST(7 AS pg_catalog.int8))",
        ),
        ("    where id == 42\n", ""),
        ("    where product_id == id\n", ""),
        # The same column of the source, but of another row.
        (
            "    let other = orders\n"
            "    inner join other on orders.id == other.product_id and other.product_id == 7\n",
            "",
        ),
        ("    where product_id + 0 == 7\n", ""),
        (
            "    let line = orders\n"
            "    left join line on orders.id == line.id and line.product_id == 7\n",
            "",
        ),
    ],
)
@pytest.mark.parametrize("dialect", DIALECTS)
def test_postgresql_tests_a_key_again_that_an_earlier_relation_has_tested(
    tmp_path: Path, dialect: str, earlier: str, held: str
) -> None:
    """The window reads that relation twice, so PostgreSQL stores it, sees no test in it and expects
    the keys of the whole column."""

    root = cli_public.project(tmp_path, {"contract.json": project_contract(dialect)})
    fields = ("id", "product_id", "ordered_at")
    owner = "line." if "line" in earlier else ""
    earlier += "    select:\n" + "".join(
        f"        {n} = {owner or 'orders.'}{n}\n" for n in fields
    )
    sql = _asof_read(root, dialect, earlier)
    end = _for(dialect, ' GROUP BY "e"."c1") AS "lb"')
    read, _, _ = sql[: sql.index(end)].rpartition(_for(dialect, '" AS "e"'))
    test = sql[len(read) + len('" AS "e"') : sql.index(end)]
    held = held.replace("{}", '"e"."c1"') if dialect == "postgres" else ""
    assert test == (f" WHERE {held}" if held else "")


@pytest.mark.parametrize("reads", [1, 2, 3])
@pytest.mark.parametrize("dialect", DIALECTS)
def test_a_relation_with_an_asof_join_is_one_join_to_its_readers(
    tmp_path: Path, dialect: str, reads: int
) -> None:
    """MySQL would run a relation of two JOINs again for each earlier row where the nullable side
    of an outer JOIN reads it, so such a relation ends in a LIMIT. The window of an asof JOIN is
    no second JOIN: its rows are the earlier ones."""

    root = cli_public.project(tmp_path, {"contract.json": project_contract(dialect)})
    names = "abc"[:reads]
    relation = CANONICAL.replace("query order_prices", "table priced")
    source = relation.replace("postgres.table", f"{dialect}.table") + "\n".join(
        [
            "\nquery order_prices:\n    from orders",
            *(f"    let {name} = priced" for name in names),
            *(f"    left join {n} on orders.id == {n}.order_id" for n in names),
            "    select:\n        id = orders.id",
            *(f"        {name} = {name}.price_cents" for name in names),
            "",
        ]
    )
    (root / "main.pietto").write_text(source, encoding="utf-8")
    sql = _asof_project(root, dialect)
    assert sql.count(" OVER (") == 1
    assert "EXISTS" not in sql and " LIMIT " not in sql


@pytest.mark.parametrize("dialect", DIALECTS)
@pytest.mark.parametrize(
    "query",
    [
        "    from priced\n    let again = priced\n"
        "    inner join again on priced.order_id == again.order_id\n"
        "    where any(p.order_id == priced.product_id for p in priced)\n"
        "    select id = priced.order_id, cents = again.price_cents\n",
        "    from priced\n    where any(p.order_id == priced.product_id for p in priced)"
        " and not any(p.product_id == priced.order_id for p in priced)\n"
        "    select id = priced.order_id\n",
        "    from orders\n"
        "    where any(p.order_id == orders.id and p.price_cents > 10 for p in priced)\n"
        "    select id = orders.id\n",
        "    from priced\n    let price = prices\n"
        "    asof left join price on priced.product_id == price.product_id"
        " and priced.ordered_at >= price.valid_from\n"
        "    where any(p.order_id == priced.product_id for p in priced)\n"
        "    select id = priced.order_id, cents = price.amount_cents\n",
    ],
    ids=["itself", "two tests", "a test", "asof beside a test"],
)
def test_a_test_reads_a_relation_with_an_asof_inner_join(
    tmp_path: Path, dialect: str, query: str
) -> None:
    """MySQL may run one `not any(...)` or two JOINs in the SQL of a relation, not both. The
    window has no `not any(...)`, so MySQL takes each of these without a LIMIT."""

    relation = CANONICAL.replace("query order_prices", "table priced")
    relation = relation.replace("asof left", "asof inner").replace(
        "select order_id = orders.id,",
        "select order_id = orders.id, product_id = orders.product_id,"
        " ordered_at = orders.ordered_at,",
    )
    root = cli_public.project(tmp_path, {"contract.json": project_contract(dialect)})
    source = f"{relation}\nquery order_prices:\n{query}"
    (root / "main.pietto").write_text(
        source.replace("postgres.table", f"{dialect}.table"), encoding="utf-8"
    )
    sql = _asof_project(root, dialect)
    assert sql.count(" OVER (") == query.count("asof") + 1
    assert sql.count("EXISTS (") == query.count("any(") and " LIMIT " not in sql


@pytest.mark.parametrize("dialect", DIALECTS)
def test_an_asof_join_beside_two_reads_of_its_earlier_relations_has_a_statement(
    tmp_path: Path, dialect: str
) -> None:
    """Neither relation that the statement reads twice is the asof JOIN's own, and MySQL takes
    each read of them from a copy."""

    root = cli_public.project(tmp_path, {"contract.json": project_contract(dialect)})
    relation = (
        "    select:\n        id\n        product_id\n        ordered_at\n"
        "        known = any(o.id == orders.product_id for o in orders)\n"
        "table few:\n    from first\n    select id, product_id, ordered_at\n"
        "    order by id\n    limit 5\n"
    )
    tail = (
        "    let marked = first\n    let every = orders\n"
        "    right join marked on few.id == marked.id\n"
        "    full join every on few.id == every.id\n"
    )
    asof = CANONICAL[CANONICAL.index("    let price") :].replace("orders.", "few.")
    source = CANONICAL[: CANONICAL.index("query order_prices")]
    source = source.replace(
        "    id: Int\n", "    id: Int\n    order_key = unique(id)\n"
    )
    source += (
        f"table first:\n    from orders\n{relation}query order_prices:\n    from few\n"
    )
    source += asof.replace("    select ", f"{tail}    select ")
    (root / "main.pietto").write_text(
        source.replace("postgres.table", f"{dialect}.table"), encoding="utf-8"
    )
    assert _asof_project(root, dialect).count(" OVER (") == 1


# Programs whose last asof JOIN reads a LEFT JOIN of `best`, a table with a LATERAL `let`.
_BESIDE_A_LET = {
    "once": """
query order_prices:
    from orders
    left join best on best.id == orders.product_id
    let price = prices
    asof KIND join price on best.found == price.product_id and orders.ordered_at >= price.valid_from
    select id = orders.id, cents = price.amount_cents
""",
    "twice": """
table first:
    from orders
    left join best on best.id == orders.product_id
    let price = prices
    asof KIND join price on best.found == price.product_id and orders.ordered_at >= price.valid_from
    select ordered_at = orders.ordered_at, cents = price.amount_cents
query order_prices:
    from first
    left join best on True
    let price = prices
    asof left join price on best.found == price.product_id and first.ordered_at >= price.valid_from
    where best.id is not None
    select cents = first.cents
""",
    "after two others": """
table first:
    from orders
    let price = prices
    asof KIND join price on orders.product_id == price.product_id and orders.ordered_at >= price.valid_from
    left join best on best.id == orders.id
    select id = orders.product_id, ordered_at = orders.ordered_at, cents = best.cents
table second:
    from first
    let price = prices
    asof inner join price on first.id == price.product_id and first.ordered_at >= price.valid_from
    where first.cents < price.amount_cents
    select id = first.id, ordered_at = first.ordered_at
query order_prices:
    from second
    left join best on best.id == second.id
    let price = prices
    asof left join price on best.found == price.product_id and second.ordered_at >= price.valid_from
    where best.product_id == 7
    select cents = price.amount_cents
""",
}


@pytest.mark.parametrize("program", _BESIDE_A_LET)
@pytest.mark.parametrize("kind", ["inner", "left"])
@pytest.mark.parametrize("dialect", DIALECTS)
def test_an_asof_join_over_a_left_join_of_a_let_with_a_limit_has_a_statement(
    tmp_path: Path, dialect: str, kind: str, program: str
) -> None:
    """MySQL keeps the LEFT JOIN apart from the LATERAL table, and the window reads copies of it. An
    earlier relation with an asof JOIN of its own is stored, and read by its name."""

    source = CANONICAL[: CANONICAL.index("query order_prices")].replace(
        "    id: Int\n", "    id: Int\n    order_key = unique(id)\n"
    )
    source += (
        "table best:\n    let top:\n        capture orders\n        from prices\n"
        "        where prices.product_id == orders.id\n"
        "        select found = prices.product_id, cents = prices.amount_cents\n"
        "        order by prices.product_id, prices.valid_from\n        limit 2\n"
        "    from orders\n    let t = top\n    inner join t on True\n    select:\n"
        "        id = orders.id\n        product_id = orders.product_id\n"
        "        found = t.found\n        cents = t.cents\n"
    )
    source += _BESIDE_A_LET[program].replace("KIND", kind)
    root = cli_public.project(tmp_path, {"contract.json": project_contract(dialect)})
    (root / "main.pietto").write_text(
        source.replace("postgres.table", f"{dialect}.table"), encoding="utf-8"
    )
    # The decoder of the tests does not follow the copies that a window reads.
    sql = json.loads(_asof_document(root, dialect, decoded=False))["sql"]
    assert sql.count(" OVER (") == source.count("    asof ")


def _asof_chain(
    steps: int, kind: str, limit: int = 0, connector: str = "postgres"
) -> str:
    """`steps` asof JOINs, each over the rows of the one before, up to `limit` of them. The
    first reads the orders."""

    source = CANONICAL[: CANONICAL.index("query order_prices")]
    source = source.replace("postgres.table", f"{connector}.table")
    earlier, kept = "orders", ""
    if limit:
        source = source.replace(
            "    id: Int\n", "    id: Int\n    o_key = unique(id)\n", 1
        )
    for step in range(1, steps + 1):
        name = f"table f{step}" if step < steps else "query order_prices"
        source += (
            f"{name}:\n    from {earlier}\n    let price = prices\n"
            f"    asof {kind} join price on {earlier}.product_id == price.product_id"
            f" and {earlier}.ordered_at >= price.valid_from\n    select:\n"
            + "".join(
                f"        {field} = {earlier}.{field}\n"
                for field in ("id", "product_id", "ordered_at")
            )
            + kept.replace("orders.", f"{earlier}.")
            + f"        c{step} = price.amount_cents\n"
            + (f"    order by {earlier}.id\n    limit {limit}\n" if limit else "")
        )
        earlier, kept = f"f{step}", kept + f"        c{step} = orders.c{step}\n"
    return source


@pytest.mark.parametrize("kind", ["left", "inner"])
@pytest.mark.parametrize("dialect", DIALECTS)
def test_a_chain_of_asof_joins_reads_each_relation_once(
    tmp_path: Path, dialect: str, kind: str
) -> None:
    """MySQL computes a relation again for a second read, so the bound of each window in a chain
    would double the work of the steps before it: that of MySQL reads the chain's first relation,
    which has each key and time of the later ones."""

    root = cli_public.project(tmp_path, {"contract.json": project_contract(dialect)})
    for steps in (2, 3, 8):
        source = _asof_chain(steps, kind, connector=dialect)
        (root / "main.pietto").write_text(source, encoding="utf-8")
        sql = _asof_project(root, dialect)
        assert sql.count(" OVER (") == steps and "EXISTS" not in sql
        assert sql.count(_for(dialect, 'AS "lb"')) == steps
        first = sql.count(_for(dialect, 'FROM "shop"."orders" AS "e"'))
        assert first == (steps if dialect == "mysql" else 1)


# The rows that a chain starts from, the key and the time that its first asof JOIN hands on, what
# reads that JOIN before the second one, and what MySQL reads for the bound of the second window:
# the relation that the chain starts from, or the second JOIN's own earlier relation, which then ends
# in a LIMIT unless MySQL stores it anyway.
_ASOF_CHAINS = {
    "filtered": ("filtered", "first.product_id", "first.ordered_at", "", "first"),
    "a computed key": (
        *("computed", "first.product_id", "first.ordered_at", "", "first"),
    ),
    "two tables": ("joined", "first.product_id", "first.ordered_at", "", "first"),
    "grouped": ("grouped", "first.product_id", "first.ordered_at", "", "first"),
    "limited": ("limited", "first.product_id", "first.ordered_at", "", "LIMIT"),
    "another key": (
        *("filtered", "first.product_id + 1", "first.ordered_at", "", "LIMIT"),
    ),
    "the price's key": (
        *("filtered", "price.amount_cents", "first.ordered_at", "", "LIMIT"),
    ),
    "the price's time": (
        *("filtered", "price.product_id", "price.valid_from", "", "LIMIT"),
    ),
    "a filter": (
        *("filtered", "first.product_id", "first.ordered_at"),
        "    where f1.id > 5\n    select f1.id, f1.product_id, f1.ordered_at\n",
        "first",
    ),
    "a JOIN": (
        *("filtered", "first.product_id", "first.ordered_at"),
        "    let other = first\n    inner join other on f1.id == other.id\n"
        "    select other.id, f1.product_id, f1.ordered_at\n",
        "first",
    ),
    "a limit": (
        *("filtered", "first.product_id", "first.ordered_at"),
        "    select f1.id, f1.product_id, f1.ordered_at\n    order by f1.id\n    limit 5\n",
        "stored",
    ),
}


@pytest.mark.parametrize("kind", ["left", "inner"])
@pytest.mark.parametrize("chain", _ASOF_CHAINS)
@pytest.mark.parametrize("dialect", DIALECTS)
def test_a_chain_over_chosen_rows_bounds_each_window_by_them(
    tmp_path: Path, dialect: str, chain: str, kind: str
) -> None:
    """The second window of a chain leaves out the joined rows of other keys and later times,
    whatever the chain starts from and wherever its key and time come from. MySQL reads for that
    rows that it does not compute with an asof JOIN again."""

    chosen, key, time, between, bound = _ASOF_CHAINS[chain]
    at = CANONICAL.index("query order_prices")
    query, earlier = CANONICAL[at:], "handed" if between else "f1"
    step = query[: query.index("    select ")].replace("orders", "first")
    source = CANONICAL[:at].replace(
        "    id: Int\n", "    id: Int\n    order_key = unique(id)\n"
    )
    source += f"table first:\n    from orders\n{_ASOF_EARLIER[chosen]}"
    source += step.replace("query order_prices", "table f1") + (
        f"    select:\n        id = first.id\n        product_id = {key}\n"
        f"        ordered_at = {time}\n"
    )
    source += f"table handed:\n    from f1\n{between}" if between else ""
    source += query.replace("orders", earlier)
    root = cli_public.project(tmp_path, {"contract.json": project_contract(dialect)})
    (root / "main.pietto").write_text(
        source.replace("asof left", f"asof {kind}").replace(
            "postgres.table", f"{dialect}.table"
        ),
        encoding="utf-8",
    )
    sql = _asof_project(root, dialect)
    assert sql.count(" OVER (") == 2 and "EXISTS" not in sql
    assert sql.count(_for(dialect, 'AS "lb"')) == 2
    # Two reads of a relation that MySQL stores are of its name.
    own = r"FROM \(SELECT \* FROM (`p\d+`) LIMIT \d+\) AS `m2` UNION ALL .*? FROM \(SELECT \* FROM \1 "
    assert bool(re.search(own, sql)) == (dialect == "mysql" and bound != "first")
    kept = " LIMIT 18446744073709551615), "
    assert sql.count(kept) == (dialect == "mysql" and bound == "LIMIT")


# What reads a relation with an asof JOIN, and whether PostgreSQL has to store its rows for it.
_ASOF_READERS = {
    "a query": ("    where priced.price_cents + 0 == priced.price_cents\n", False),
    "groups": ("    group by priced.product_id\n", False),
    "a JOIN": ("    let o = orders\n    left join o on priced.id == o.id\n", True),
    "a test": (
        "    where any(o.id == priced.price_cents for o in orders)\n",
        True,
    ),
    "an asof JOIN": (
        "    let price = prices\n    asof left join price on"
        " priced.product_id == price.product_id and priced.ordered_at >= price.valid_from\n",
        True,
    ),
}


@pytest.mark.parametrize("reader", _ASOF_READERS)
@pytest.mark.parametrize("kind", ["left", "inner"])
def test_postgresql_computes_the_window_of_an_asof_join_once(
    tmp_path: Path, kind: str, reader: str
) -> None:
    """PostgreSQL would compute a window on the inner side of a nested loop again for each row of
    the other: of the asof JOIN itself, where that is INNER or a later test of the price makes it
    so, or of a JOIN after it. The asof JOIN is a LEFT one, takes no later test in, and is stored
    where anything but plain scans reads it."""

    read, stored = _ASOF_READERS[reader]
    at = CANONICAL.index("query order_prices")
    relation = CANONICAL[at:].replace("query order_prices", "table priced")
    relation = relation.replace("asof left", f"asof {kind}").replace(
        "select order_id = orders.id,",
        "select id = orders.id, product_id = orders.product_id,"
        " ordered_at = orders.ordered_at,",
    )
    source = CANONICAL[:at].replace(
        "    id: Int\n", "    id: Int\n    order_key = unique(id)\n"
    )
    shown = (
        "select product_id = priced.product_id, n = count()"
        if reader == "groups"
        else "select id = priced.id"
    )
    source += f"{relation}query order_prices:\n    from priced\n{read}    {shown}\n"
    root = cli_public.project(tmp_path, {"contract.json": project_contract("postgres")})
    (root / "main.pietto").write_text(source, encoding="utf-8")
    sql = _asof_project(root, "postgres")
    form = _ASOF_KEYED["postgres"]
    form = form[form.index(' JOIN "shop"."prices" AS "m1"') :]
    once = _ASOF_MATCH if kind == "inner" else ""
    assert " LEFT" + form.format(once=once + ("" if stored else " OFFSET 0")) in sql
    assert sql.count(" AS MATERIALIZED (") == stored


# Later tests of an asof JOIN and what they read, by whether its window leaves their rows out.
_FIRST_TESTS = {
    "a range": ("1 <= orders.id <= 5", True),
    "an or": ("orders.id == 4 or orders.product_id in (2, 3)", True),
    "an any": ("not any(o.product_id == orders.id for o in orders)", True),
    # These read the price, or could fail for an order that the JOIN or another test drops.
    "both sides": ("orders.id == price.amount_cents", False),
    "the price": ("price.amount_cents > 3", False),
    "a sum": ("orders.id + 1 > 4", False),
    "a quotient": ("10 / orders.id > 1", False),
}


@pytest.mark.parametrize("dialect", DIALECTS)
@pytest.mark.parametrize("kind", ["left", "inner"])
@pytest.mark.parametrize("test", _FIRST_TESTS)
def test_a_project_asof_join_reads_only_the_rows_that_a_later_test_keeps(
    test: str, kind: str, dialect: str, tmp_path: Path
) -> None:
    """No server tests a row of a window's result before the window. The tests of the earlier rows
    are a stage before it, which both reads of the window take, and stand nowhere else."""

    condition, moves = _FIRST_TESTS[test]
    root = cli_public.project(tmp_path, {"contract.json": project_contract(dialect)})
    source = CANONICAL.replace("postgres.table", f"{dialect}.table")
    source = source.replace("asof left", f"asof {kind}").replace(
        "    select order_id",
        f"    where:\n        {condition}\n        price.amount_cents < 90\n    select order_id",
    )
    (root / "main.pietto").write_text(source, encoding="utf-8")
    sql = _asof_project(root, dialect)
    first = re.match(
        _for(
            dialect, r'WITH "f0" AS \(SELECT (.*?) FROM "shop"."orders" AS "m0" WHERE '
        ),
        sql,
    )
    assert (first is not None) == moves
    assert sql.count(_for(dialect, 'FROM "f0" AS ')) == 2 * moves
    assert sql.count(_for(dialect, 'FROM "shop"."orders" AS ')) == (
        (1 if moves else 2) + (test == "an any")
    )
    assert sql.count("EXISTS (") == (test == "an any")
    assert "90" in sql.partition(_for(dialect, '"side" <> 0'))[2]
    if test == "a range":
        assert first is not None
        # The window carries no column that only the test reads.
        columns = _for(dialect, '"m0"."{0}" AS "{0}"')
        assert first[1] == ", ".join(
            columns.format(name) for name in ("id", "product_id", "ordered_at")
        )


# Parts of a program whose later query tests `id`, a field of the earlier rows of an asof JOIN: what
# can fail in it, and whether that test stands before the JOIN. A test that can fail is no better
# where a relation below computes its value, and nor is a value that the server computes for the
# one id that the test keeps in another relation.
_BESIDE = {
    "nothing": ({}, True),
    "the asof query": ({"own": "10 / price_cents > 2"}, False),
    "an any": (
        {"own": "any(o.product_id == priced.id and 10 / o.id > 2 for o in orders)"},
        False,
    ),
    "the last query": ({"last": "10 / price_cents > 2"}, False),
    "a value": ({"share": "10 / orders.id", "own": "share > 2"}, False),
    "a sum of groups": ({"beside": "10 / sum(id)"}, False),
    "a count of groups": ({"beside": "count()"}, True),
}


def _tested_beside(case: str) -> str:
    parts = _BESIDE[case][0]
    at = CANONICAL.index("query order_prices")
    source = CANONICAL[:at]
    query = CANONICAL[at:].replace("query order_prices", "table priced")
    share = parts.get("share", "orders.id")
    query = query.replace(
        "select order_id = orders.id,", f"select share = {share}, id = orders.id,"
    )
    source += query + "\ntable chosen:\n    from priced\n"
    if own := parts.get("own"):
        source += f"    where {own}\n"
    source += "    select id, price_cents\n"
    beside = parts.get("beside")
    if beside:
        source += (
            "\ntable groups:\n    from orders\n    group by product_id\n"
            f"    select product_id, n = {beside}\n"
        )
    source += "\nquery order_prices:\n    from chosen\n"
    if beside:
        source += "    inner join groups on groups.product_id == chosen.id\n"
    source += "    where:\n        chosen.id == 42\n"
    if last := parts.get("last"):
        source += f"        {last}\n"
    return source + "    select chosen.id, chosen.price_cents\n"


@pytest.mark.parametrize("dialect", [*DIALECTS, "sqlite"])
@pytest.mark.parametrize("case", _BESIDE)
def test_no_test_moves_in_a_statement_that_could_then_fail(
    case: str, dialect: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """After the move the server could compute a quotient for a row, a price or a group that it had
    left out. A project and a single file have one rule."""

    moves = _BESIDE[case][1]
    source = _tested_beside(case).replace("postgres.table", f"{dialect}.table")
    if dialect == "sqlite":
        source = source.replace('"shop.', '"')
    else:
        contract = {"contract.json": project_contract(dialect)}
        root = cli_public.project(tmp_path / "project", contract)
        (root / "main.pietto").write_text(source, encoding="utf-8")
        before = _asof_project(root, dialect).partition(" OVER (")[0]
        assert ("42" in before) == moves
    code, text = _asof_sql(tmp_path, capsys, source, dialect)
    assert code == 0, text
    assert (_for(dialect, '"orders"."id" = 42') in text) == moves


# What a relation below computes for a later test, and whether that test may stand before the JOIN.
_COMPUTED = {
    "a field": ("id", True),
    "a call": ("coalesce(id, 0)", True),
    "a quotient": ("10 / id", False),
    "a quotient in a call": ("coalesce(10 / id, 0)", False),
    "a window": ("row_number() window(order by id)", True),
}


@pytest.mark.parametrize("later", [False, True], ids=["own", "later query"])
@pytest.mark.parametrize("dialect", [*DIALECTS, "sqlite"])
@pytest.mark.parametrize("value", _COMPUTED)
def test_a_test_of_a_value_that_can_fail_stays_behind_an_asof_join(
    value: str,
    dialect: str,
    later: bool,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """The `where` below keeps the id 0 from the quotient, but a server runs the test that moved
    first where that costs less."""

    computed, moves = _COMPUTED[value]
    at = CANONICAL.index("query order_prices")
    query = CANONICAL[at:].replace("orders", "shares")
    test = "    where share == 42\n"
    if later:
        query = query.replace("query order_prices", "table priced")
        query = query.replace("select order_id = shares.id,", "select shares.share,")
        query += (
            f"\nquery order_prices:\n    from priced\n{test}    select price_cents\n"
        )
    else:
        query = query.replace("    select", test + "    select")
    source = CANONICAL[:at].replace(
        "id: Int\n", "id: Int\n    own = unique(id)\n", 1
    ) + (
        "table shares:\n    from orders\n    where any(p.product_id == orders.id for p in prices)\n"
        f"    select id, product_id, ordered_at, share = {computed}\n\n{query}"
    )
    source = source.replace("postgres.table", f"{dialect}.table")
    if dialect == "sqlite":
        source = source.replace('"shop.', '"')
    else:
        contract = {"contract.json": project_contract(dialect)}
        root = cli_public.project(tmp_path / "project", contract)
        (root / "main.pietto").write_text(source, encoding="utf-8")
        before = _asof_project(root, dialect).partition(_for(dialect, '"side" <> 0'))[0]
        assert ("42" in before) == moves
    code, text = _asof_sql(tmp_path, capsys, source, dialect)
    assert code == 0, text
    # A file for PostgreSQL or MySQL has each test of the asof query's own `where` before the window.
    moves |= not later and dialect != "sqlite"
    before = text.partition(_for(dialect, '"side" <> 0'))[0]
    assert ("42" in before) == moves


@pytest.mark.parametrize(
    ("test", "read"),
    [
        ("orders.product_id > 42", "(+`orders`.`product_id`) > 42"),
        (
            "2 <= orders.product_id <= 42",
            "(+`orders`.`product_id`) BETWEEN 2 AND 42",
        ),
        ("orders.id in (2, 42)", "`orders`.`id` IN (2, 42)"),
        ("orders.id == 2 or orders.id == 42", "`orders`.`id` = 42"),
        # A column that the window does not read, in a test that most rows can pass.
        ("orders.id > 42", None),
        ("orders.id not in (2, 42)", None),
        ("orders.id == 2 or orders.id != 42", None),
        (
            "any(o.id == orders.id and o.id < 42 for o in orders)",
            "`_pietto_value_1`.`id` < 42",
        ),
        ("orders.id == 42 and 10 / price.amount_cents > 2", None),
    ],
    ids=[
        "one bound",
        "two bounds",
        "values",
        "either value",
        "a bound of another column",
        "all but values",
        "all but one",
        "any",
        "beside a quotient",
    ],
)
def test_the_window_of_a_sqlite_file_looks_up_no_range_by_an_index(
    test: str, read: str | None, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """SQLite takes a range for few rows, and looks each of them up. The `+` keeps it from that in
    the three reads of the window; the query's own test has none. Beside a test that can fail
    the window has none at all, and nor has it one of a column that it does not read, for which SQLite
    fetches each row of the table, unless that finds few rows."""

    source = CANONICAL.replace("postgres.table", "sqlite.table").replace('"shop.', '"')
    source = source.replace("    select", f"    where {test}\n    select")
    code, sql = _asof_sql(tmp_path, capsys, source, "sqlite")
    assert code == 0, sql
    window, _, after = sql.rpartition("LIMIT -1")
    if read is None:
        assert "42" not in window
        return
    assert window.count(read) == 3
    own = read.replace("(+`orders`.`product_id`)", "`orders`.`product_id`")
    assert own in after and "+" not in after


@pytest.mark.parametrize("dialect", DIALECTS)
@pytest.mark.parametrize("bound", ["parameters", "literals"])
def test_a_test_moves_before_an_asof_join_if_the_bound_values_keep_their_order(
    bound: str, dialect: str, tmp_path: Path
) -> None:
    """The document gives each bound value the place that it has in the whole query."""

    mine, last = ("orders.id > 42", "price.amount_cents < 90")
    source = CANONICAL.replace("postgres.table", f"{dialect}.table")
    options = ["--literal-policy", "bind-safe"]
    contract = json.loads(project_contract(dialect))
    protocol = {"postgres": "postgres_extended", "mysql": "mysql_prepared"}[dialect]
    contract["environment"].append(
        {"key": "parameter_protocol", "scope": "statement", "value": protocol}
    )
    if bound == "parameters":
        mine, last, options = ("orders.id > low", "price.amount_cents < high", [])
        source = source.replace("order_prices:", "order_prices(low: Int, high: Int):")
    for tests, moves in ((f"{mine} and {last}", True), (f"{last} and {mine}", False)):
        root = cli_public.project(
            tmp_path / str(moves), {"contract.json": json.dumps(contract)}
        )
        (root / "main.pietto").write_text(
            source.replace(
                "    select order_id", f"    where {tests}\n    select order_id"
            ),
            encoding="utf-8",
        )
        document = json.loads(_asof_document(root, dialect, *options))
        assert (_for(dialect, '"f0" AS (') in document["sql"]) == moves
        uses = document["parameter_uses"]
        assert [use["server_index"] for use in uses] == [1, 2]


_FEW_JOINS = "left join o on o.id == orders.id"
_MORE_JOINS = "\n    let n = orders\n    left join n on n.id == o.product_id"


@pytest.mark.parametrize("later", [False, True], ids=["own", "later query"])
@pytest.mark.parametrize(
    ("joins", "test", "moved"),
    [
        (_FEW_JOINS, "first != 42", False),
        (_FEW_JOINS, "second != 42", False),
        (_FEW_JOINS.replace("left", "inner"), "first != 42", True),
        (_FEW_JOINS + _MORE_JOINS, "first != 42", False),
        (_FEW_JOINS + _MORE_JOINS.replace("left", "inner"), "first != 42", True),
        (_FEW_JOINS + _MORE_JOINS.replace("left", "inner"), "other != 42", True),
        # Another test finds few, of the earlier rows and of the prices.
        (_FEW_JOINS, "first != 42 and other == 3", True),
        (_FEW_JOINS, "first != 42 and cents == 3", False),
    ],
)
def test_the_window_of_a_sqlite_file_leaves_out_what_only_a_left_join_reads(
    joins: str,
    test: str,
    moved: bool,
    later: bool,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """SQLite leaves such a JOIN out of the read of the distinct keys, where only the test would then
    fetch each row of the table."""

    fields = {
        "first": "orders.id",
        "second": "o.id",
        "other": "o.product_id",
        "cents": "price.amount_cents",
    }
    source = CANONICAL.replace("postgres.table", "sqlite.table").replace('"shop.', '"')
    head, query = source.split("query order_prices:")
    query = query.replace(
        "    asof", f"    let o = orders\n    {joins}\n    asof", 1
    ).partition("    select")[0]
    shown = ", ".join(f"{name} = {field}" for name, field in fields.items())
    if later:
        source = f"{head}table priced:{query}    select {shown}\n\n"
        source += f"query order_prices:\n    from priced\n    where {test}\n    select first\n"
    else:
        for name, field in fields.items():
            test = re.sub(rf"\b{name}\b", field, test)
        source = (
            f"{head}query order_prices:{query}    where {test}\n    select {shown}\n"
        )
    code, sql = _asof_sql(tmp_path, capsys, source, "sqlite")
    assert code == 0, sql
    window, _, after = sql.rpartition("LIMIT -1")
    assert (window.count(" <> 42"), after.count(" <> 42")) == (3 * moved, 1), sql
    # A later test stands in its own query, or in that of the asof JOIN.
    last = after.rpartition("SELECT")[2] if later else after
    assert (" <> 42" in last) == (not later or not moved)


@pytest.mark.parametrize("value", ["id == 5", "c1 == 5"])
def test_a_sqlite_file_puts_a_later_test_beside_the_one_that_finds_few(
    value: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """In the query of the first asof JOIN, or in that of the second, which alone has the first price
    before it. The ids are no column that a window else reads."""

    source = _asof_chain(2, "left", connector="sqlite").replace('"shop.', '"')
    source = source.replace("query order_prices:", "table late:")
    source += f"\nquery order_prices:\n    from late\n    where {value} and id != 42\n    select id, c2\n"
    code, sql = _asof_sql(tmp_path, capsys, source, "sqlite")
    assert code == 0, sql
    assert (sql.count(" = 5"), sql.count(" <> 42")) == (4, 4), sql


# What stands between an asof JOIN and the test of a later query, and whether the test goes below.
_BETWEEN = {
    "a query": ("", True),
    "a left join": ("    let o = orders\n    left join o on o.id == priced.id\n", True),
    "a right join": (
        "    let o = orders\n    right join o on o.id == priced.id\n",
        False,
    ),
    "a full join": (
        "    let o = orders\n    full join o on o.id == priced.id\n",
        False,
    ),
    "a limit": ("limit", False),
    "groups": ("groups", False),
    "distinct": ("distinct", False),
    "a window": ("window", False),
    "a second reader": ("again", False),
}


def _first_tests_below(between: str, dialect: str) -> str:
    """`priced` is an asof JOIN, `steps` what stands between, and `order_prices` tests `id`."""

    part = _BETWEEN[between][0]
    at = CANONICAL.index("query order_prices")
    source = CANONICAL[:at].replace(
        "    id: Int\n", "    id: Int\n    order_key = unique(id)\n"
    )
    source += (
        CANONICAL[at:]
        .replace("query order_prices", "table priced")
        .replace("select order_id = orders.id,", "select id = orders.id,")
    )
    shown = "    select id = priced.id, cents = priced.price_cents\n"
    plain = "    select:\n        id\n        cents = price_cents\n"
    steps = {
        "limit": plain + "    order by id\n    limit 5\n",
        "groups": "    group by id\n    select id, cents = max(price_cents)\n",
        "distinct": "    select distinct:\n        id\n        cents = price_cents\n",
        "window": plain
        + "        n = row_number() window(order by id)\n    qualify n < 9\n",
        "again": plain,
        "": plain,
    }.get(part, part + shown)
    source += f"\ntable steps:\n    from priced\n{steps}"
    tail = "    let p = priced\n    left join p on p.id == steps.id\n"
    source += (
        "\nquery order_prices:\n    from steps\n"
        + (tail if part == "again" else "")
        + "    where steps.id == 42\n    select steps.id, steps.cents\n"
    )
    return source.replace("postgres.table", f"{dialect}.table")


@pytest.mark.parametrize("dialect", DIALECTS)
@pytest.mark.parametrize("between", _BETWEEN)
def test_the_test_of_a_later_query_stands_before_an_asof_join_below(
    between: str, dialect: str, tmp_path: Path
) -> None:
    """Each row on the way is one of the earlier relation, and nothing else reads it."""

    root = cli_public.project(tmp_path, {"contract.json": project_contract(dialect)})
    source = _first_tests_below(between, dialect)
    (root / "main.pietto").write_text(source, encoding="utf-8")
    sql = _asof_project(root, dialect)
    before, _, after = sql.partition(" OVER (")
    moved = _BETWEEN[between][1]
    assert ("42" in before, "42" in after) == (moved, not moved)


@pytest.mark.parametrize("dialect", DIALECTS)
def test_the_test_of_a_group_stands_before_an_asof_join_and_on_mysql_before_a_value(
    dialect: str, tmp_path: Path
) -> None:
    """MySQL can compute a value of a group that the test leaves out, and fail in it, so there the
    test has a copy before that value too."""

    head, query = CANONICAL.split("query order_prices:")
    head += (
        "table daily:\n    from orders\n    group by product_id\n    select:\n"
        "        product_id\n        id = count() * 2\n        ordered_at = max(ordered_at)\n\n"
    )
    query = query.replace("orders", "daily").replace(
        "    select", "    where daily.product_id == 42\n    select"
    )
    root = cli_public.project(tmp_path, {"contract.json": project_contract(dialect)})
    (root / "main.pietto").write_text(
        f"{head}query order_prices:{query}".replace(
            "postgres.table", f"{dialect}.table"
        ),
        encoding="utf-8",
    )
    # The decoder of the tests does not know a copy before a value of a group.
    sql = json.loads(_asof_document(root, dialect, decoded=False))["sql"]
    values, _, join = sql.partition(_for(dialect, '"f0" AS ('))
    assert ("42" in values, "42" in join) == (dialect == "mysql", True)


@pytest.mark.parametrize("dialect", [*DIALECTS, "sqlite"])
@pytest.mark.parametrize("between", _BETWEEN)
def test_a_file_puts_the_test_of_a_later_query_before_an_asof_join_below(
    between: str, dialect: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The statement of the later query has the test there; that of `priced` itself has none."""

    source = _first_tests_below(between, dialect)
    if dialect == "sqlite":
        source = source.replace('"shop.', '"')
    path = tmp_path / "shop.pietto"
    path.write_text(source, encoding="utf-8")
    code = cli.main(["emit-sql", str(path), "--dialect", dialect, "--format", "json"])
    document = json.loads(capsys.readouterr().out)
    sql = {item["name"]: item["sql"] for item in document["artifacts"]}
    if "order_prices" not in sql:
        assert code and between in {"a full join", "distinct"}, document
        return
    moved = _BETWEEN[between][1]
    window = re.search(r"(?s)(.*)ROWS (?:BETWEEN )?UNBOUNDED", sql["order_prices"])
    rows = re.search(r"(?s)__pietto_times.*?__pietto_latest", sql["order_prices"])
    inside = (rows[0] if dialect == "sqlite" and rows else window and window[1]) or ""
    kept = _for(dialect, '"orders"."id"') if dialect != "sqlite" else "`orders`.`id`"
    inner = sql["order_prices"].count(f"{kept} = 42")
    assert (inner > 0) == moved and "42" not in sql["priced"], inside


@pytest.mark.parametrize("dialect", DIALECTS)
def test_two_later_tests_stand_before_the_first_asof_join_of_a_chain(
    dialect: str, tmp_path: Path
) -> None:
    """Each in a stage of its own filter. One that reads the first price goes before the second."""

    chain = _asof_chain(2, "left", connector=dialect)
    source = chain.replace("query order_prices:", "table late:")
    source = source.replace(
        "f1.ordered_at >= price.valid_from\n",
        "f1.ordered_at >= price.valid_from\n    where f1.id > 7 and f1.c1 < 5\n",
    )
    source += (
        "query order_prices:\n    from late\n    where id < 9\n    select id, c1, c2\n"
    )
    root = cli_public.project(tmp_path, {"contract.json": project_contract(dialect)})
    (root / "main.pietto").write_text(source, encoding="utf-8")
    sql = _asof_project(root, dialect)
    first, second = sql.split(" OVER (")[:2]
    assert re.findall(_for(dialect, r'"(f\d+)" AS \('), first) == ["f0", "f1"]
    assert re.findall(_for(dialect, r'"(f\d+)" AS \('), second) == ["f2"]
    bounds = [
        part.count(f"CAST({n} AS ") for part in (first, second) for n in (7, 9, 5)
    ]
    assert bounds == [1, 1, 0, 0, 0, 1]
    assert _for(dialect, 'FROM "f0" AS "m0" WHERE') in first


@pytest.mark.parametrize("dialect", DIALECTS)
@pytest.mark.parametrize(
    ("relation", "kinds", "read", "wide"),
    [
        ("orders", ["Json"], True, True),
        ("orders", ["Json"], False, False),
        ("orders", ["Bytes"] * 4, True, True),
        ("orders", ["Bytes"] * 3, True, False),
        ("orders", ["Text"] * 4, True, True),
        ("orders", ["Text"] * 3, True, False),
        ("orders", ["Bytes", "Text", "Text", "Text"], True, True),
        ("prices", ["Json", *["Bytes"] * 4], True, False),
    ],
)
def test_a_mysql_asof_join_sorts_wide_earlier_rows_by_position(
    tmp_path: Path,
    dialect: str,
    relation: str,
    kinds: list[str],
    read: bool,
    wide: bool,
) -> None:
    """MySQL refuses to sort a row whose documents, BLOBs and long texts are larger than its sort
    buffer (error 1038), and the window sorts every column of the earlier relation that a later
    stage reads. The statement leaves out the others. Beside a column that can hold more than
    70,000 bytes MySQL sorts the rows by their position."""

    shape = {
        "orders": "    ordered_at: Timestamp\n",
        "prices": "    amount_cents: Int\n",
    }
    names = [f"wide{n}" for n in range(len(kinds))]
    fields = "".join(f"    {n}: {kind}\n" for n, kind in zip(names, kinds, strict=True))
    source = CANONICAL.replace(shape[relation], shape[relation] + fields)
    if read:
        scope = "orders" if relation == "orders" else "price"
        columns = "".join(f"{name} = {scope}.{name}, " for name in names)
        source = source.replace("    select ", f"    select {columns}")
    contract = json.loads(project_contract(dialect))
    declared = next(
        item["fields"]
        for item in contract["sources"]
        if item["selector"]["name"] == relation
    )
    postgres = dialect == "postgres"
    storage = {
        "Json": "pg_jsonb" if postgres else "my_json",
        "Bytes": "pg_bytea" if postgres else "my_blob",
        "Text": "pg_text" if postgres else "my_varchar",
    }
    text = {
        "max_characters": 16383,
        "encoding": "UTF8" if postgres else "utf8mb4",
        "collation": "C" if postgres else "utf8mb4_0900_bin",
        "padding": "NO PAD",
    }
    first = len(declared)
    declared.extend(
        {
            "ordinal": first + n,
            "name": name,
            "column": name,
            "representation": {
                "storage": {"kind": storage[kind]}
                | ({"length": 16383} if storage[kind] == "my_varchar" else {}),
                "nullable": False,
                "domain": {"kind": kind.lower()} | (text if kind == "Text" else {}),
            },
        }
        for n, (name, kind) in enumerate(zip(names, kinds, strict=True))
    )
    root = cli_public.project(tmp_path, {"contract.json": json.dumps(contract)})
    (root / "main.pietto").write_text(
        source.replace("postgres.table", f"{dialect}.table"), encoding="utf-8"
    )
    sql = _asof_project(root, dialect)
    assert " OVER (" in sql and "EXISTS (" not in sql
    column = [
        "`u`.`side`, `u`.`wide`, MAX(",
        "1 AS `side`, CAST(NULL AS CHAR(100000)) AS `wide` FROM",
        ", 0, NULL FROM",
    ]
    for part in column:
        assert (part in sql) == (wide and not postgres)


def test_a_chain_of_asof_joins_too_deep_for_mysql_keeps_the_latest_row_tests(
    tmp_path: Path,
) -> None:
    """MySQL takes 64 SELECTs inside one another, the relations of a chain among them, and a
    window adds more of them than the test. A chain that the tests keep below is not refused."""

    root = cli_public.project(tmp_path, {"contract.json": project_contract("mysql")})
    for steps, windows, tests in ((16, 16, 0), (17, 0, 17)):
        source = _asof_chain(steps, "left", connector="mysql")
        (root / "main.pietto").write_text(source, encoding="utf-8")
        sql = _asof_project(root, "mysql")
        assert (sql.count(" OVER ("), sql.count("EXISTS")) == (windows, tests)


_ASOF = f"asof left join price on {KEY} and {TIME}"
_P2 = (
    "let p2 = prices_id\n    left join p2 on orders.id == p2.id\n    let price = prices"
)
_ORDERS = 'FROM "shop"."orders" AS "orders"'


@pytest.mark.parametrize("dialect", (*DIALECTS, "sqlite"))
@pytest.mark.parametrize(
    "parts, earlier, form",
    [
        pytest.param(
            {
                "join": "asof inner join rate on orders.ordered_at >= rate.valid_from",
                "let": "let rate = rates",
                "select": "select order_id = orders.id",
            },
            _ORDERS,
            {
                "kind": "inner",
                "joined": '"shop"."rates" AS "rate"',
                "keys": (),
                "time": ('"orders"."ordered_at"', '"rate"."valid_from"'),
            },
            id="no_key",
        ),
        pytest.param(
            {
                "join": "asof left join p on orders.product_id == p.product_id and p.valid_on <= orders.ordered_on",
                "let": "let p = prices_on",
                "select": "select order_id = orders.id",
            },
            _ORDERS,
            {
                "kind": "left",
                "joined": '"shop"."prices_on" AS "p"',
                "keys": (('"orders"."product_id"', '"p"."product_id"'),),
                "time": ('"orders"."ordered_on"', '"p"."valid_on"'),
                "time_type": "Date",
                "on": (
                    '"orders"."product_id" = "p"."product_id"',
                    '"p"."valid_on" <= "orders"."ordered_on"',
                ),
            },
            id="date",
        ),
        pytest.param(
            {
                "join": "asof left join p on orders.region == p.region and orders.product_id == p.product_id"
                " and orders.ordered_at >= p.valid_from",
                "let": "let p = prices3",
                "select": "select order_id = orders.id",
            },
            _ORDERS,
            {
                "kind": "left",
                "joined": '"shop"."prices3" AS "p"',
                "keys": (
                    ('"orders"."region"~', '"p"."region"~'),
                    ('"orders"."product_id"', '"p"."product_id"'),
                ),
                "time": ('"orders"."ordered_at"', '"p"."valid_from"'),
            },
            id="two_keys",
        ),
        # Each read of the earlier rows has the FROM line and each JOIN line before the asof JOIN.
        pytest.param(
            {"join": _ASOF, "let": _P2, "select": "select order_id = orders.id"},
            f'{_ORDERS}\nLEFT JOIN "shop"."prices_id" AS "p2" ON "orders"."id" = "p2"."id"',
            {"kind": "left", "joined": '"shop"."prices" AS "price"'},
            id="join_before",
        ),
    ],
)
def test_an_asof_join_reads_each_latest_row_through_a_window(
    parts: dict[str, str],
    earlier: str,
    form: dict[str, object],
    dialect: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    source = asof_query(connector=dialect, **parts)  # type: ignore[arg-type]
    if dialect == "sqlite":
        source = source.replace('"shop.', '"')
    code, sql = _asof_sql(tmp_path, capsys, source, dialect)
    assert code == 0, sql
    if dialect == "sqlite":
        sides = {k: v for k, v in form.items() if k not in ("time_type", "on")}
        rows = _sqlite_latest_rows(earlier=earlier, **sides)  # type: ignore[arg-type]
    else:
        rows = _latest_rows(dialect, earlier=earlier, **form)  # type: ignore[arg-type]
    assert sql.endswith(f"\n{rows}")


def _asof_sql(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], source: str, dialect: str
) -> tuple[int, str]:
    """The exit code and the SQL of the last query of `source`, or the whole output."""

    path = tmp_path / "shop.pietto"
    path.write_text(source, encoding="utf-8")
    code = cli.main(["emit-sql", str(path), "--dialect", dialect, "--format", "json"])
    output = capsys.readouterr().out
    return code, output if code else json.loads(output)["artifacts"][-1]["sql"]


# What `recent` ends with, and how often `q` reads it beside the asof JOIN.
_STORED = "    order by orders.id\n    limit 10\n"
# The latest time for one earlier row, where MySQL computes no window.
_LATEST = "(SELECT `__pietto_later`.`valid_from` FROM "
_LATEST_TIME = "`__pietto_asof`.`latest_t`"
_FORMS = {"window": ("", 0), "stored": (_STORED, 0), "again": (_STORED, 1)}


def _over_table(form: str, reads: int | None = None) -> str:
    """`q` over the table `recent` of the file."""

    tail, others = _FORMS[form]
    names = "abc"[: others if reads is None else reads]
    shapes, query = asof_query(
        "\n    ".join(
            [_ASOF, *(f"left join {n} on {n}.id == orders.id" for n in names)]
        ),
        let="\n    ".join(
            ["let price = prices", *(f"let {n} = recent" for n in names)]
        ),
        connector="mysql",
    ).split("\nquery q:")
    table = (
        "\ntable recent:\n    from orders\n    select id = orders.id,"
        " product_id = orders.product_id, ordered_at = orders.ordered_at\n"
    )
    query = query.replace("from orders", "from recent").replace("orders.", "recent.")
    # The first `id` is the orders'. A limit needs an order without ties.
    shapes = shapes.replace(
        "    id: Int\n", "    id: Int\n    order_key = unique(id)\n", 1
    )
    return f"{shapes}{table}{tail}\nquery q:{query}"


@pytest.mark.parametrize("form", _FORMS)
def test_mysql_reads_every_row_of_an_earlier_table_that_it_stores(
    form: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """MySQL can lose rows of the later reads by name of a relation that it keeps in one
    temporary table, so each read is a SELECT of all its rows, for any number of reads."""

    code, sql = _asof_sql(tmp_path, capsys, _over_table(form), "mysql")
    assert code == 0, sql
    kept = "(\nSELECT *\nFROM `recent`\nLIMIT 18446744073709551615\n)"
    recent = f"FROM {'`recent`' if form == 'window' else kept} AS `recent`"
    rows = _latest_rows(
        "mysql",
        "left",
        recent,
        "`shop`.`prices` AS `price`",
        (("`recent`.`product_id`", "`price`.`product_id`"),),
        ("`recent`.`ordered_at`", "`price`.`valid_from`"),
    )
    other = f"\nLEFT JOIN {kept} AS `a` ON `a`.`id` = `__pietto_asof`.`__pietto_asof_0`"
    assert sql.endswith(rows + (other if form == "again" else ""))
    assert re.findall(r"/\*\+.*?\*/", sql) == [mysql_hint(again=True)]
    code, sql = _asof_sql(tmp_path, capsys, _over_table("stored", 2), "mysql")
    assert (code, sql.count(kept)) == (0, 4)


@pytest.mark.parametrize("others", [0, 1, 2])
def test_a_mysql_asof_join_reads_every_row_of_a_relation_with_two_joins(
    others: int, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """An outer JOIN that reads `recent` would run its two JOINs again for each row, so MySQL
    keeps it in a table that all reads share, and the window keeps its bound."""

    source = _over_table("window", others)
    joins = (
        "let x = orders\n    left join x on x.id == orders.id and x.product_id == 1\n"
        "    let y = orders\n    inner join y on y.id == orders.id\n    "
    )
    source = source.replace(
        "from orders\n    select id =", f"from orders\n    {joins}select id ="
    )
    code, sql = _asof_sql(tmp_path, capsys, source, "mysql")
    assert code == 0, sql
    assert "`__pietto_reach`" in sql and "NOT (EXISTS (" not in sql
    # Its definition, and the two reads of the window and the other ones.
    assert sql.count("INNER JOIN `shop`.`orders` AS `y`") == 1
    assert sql.count("FROM `recent`") == 2 + others


def _with_key_types(source: str, order: str, price: str) -> str:
    """`source` with another type of the `product_id` of its orders and of its prices."""

    for shape, kind in (("Order", order), ("Price", price)):
        source, changed = re.subn(
            rf"(shape {shape}:\n(?:    .*\n)*?    product_id: )Int",
            rf"\g<1>{kind}",
            source,
        )
        assert changed == 1, shape
    return source


@pytest.mark.parametrize("types", [("Json", "Json"), ("Any", "Int"), ("Int", "Any")])
@pytest.mark.parametrize("dialect", DIALECTS)
def test_mysql_looks_up_the_latest_time_of_a_json_or_any_key(
    dialect: str,
    types: tuple[str, str],
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """MySQL sorts the arrays and objects of a Json column as equals, and one column for a
    text and a number tells '1.0' from 1, so a window would not have the rows of one key
    together. A subquery beside each earlier row, which MySQL runs once, finds its latest time: for
    an `Any` one of two, as the index can miss a row of the first."""

    source = _with_key_types(asof_query(_ASOF, connector=dialect), *types)
    code, sql = _asof_sql(tmp_path, capsys, source, dialect)
    assert code == 0, sql
    window = dialect == "postgres"
    assert sql.count(" OVER (") == window
    searches = 0 if window else 1 if types[0] == "Json" else 2
    assert sql.count(_LATEST) == searches
    assert (f", {_LATEST}" in sql, f" ELSE {_LATEST}" in sql) == (
        searches == 1,
        searches == 2,
    )
    assert "EXISTS" not in sql and "<=>" not in sql
    # MySQL would find these rows by the time alone, which many can share.
    apart = f"(COALESCE(`price`.`valid_from`) = COALESCE({_LATEST_TIME}) AND "
    assert (apart in sql) == (not window)


@pytest.mark.parametrize("kind", ["left", "inner"])
@pytest.mark.parametrize("both", [False, True])
@pytest.mark.parametrize(
    "early, after, tail, hashed",
    [
        ("", "", "", True),
        ("", "    where price.amount_cents > 3\n", "", True),
        ("", "    left join p2 on p2.id == price.amount_cents\n", "", True),
        ("", "    right join p2 on p2.id == price.amount_cents\n", "", False),
        ("", "    right join p2 on p2.id == orders.id\n", "", False),
        # Many orders can have one product, or ids above a number.
        ("", "    where orders.id > 42\n", "", True),
        ("", "    where orders.customer_id == 42\n", "", True),
        ("", "    where orders.id == 42 or orders.id == 43\n", "", True),
        ("", "    where orders.id == 42\n", "", False),
        ("", "    where 42 == orders.id\n", "", False),
        ("", "    where orders.id in (1, 2)\n", "", False),
        ("where orders.id == 42", "", "", False),
        ("where orders.id > 3", "    where orders.id == 42\n", "", False),
        ("where orders.id > 3", "    where orders.customer_id == 42\n", "", True),
        ("", "", "    order by orders.id\n    limit 5\n", False),
    ],
)
def test_mysql_hashes_the_latest_rows_of_an_any_key(
    early: str,
    after: str,
    tail: str,
    hashed: bool,
    both: bool,
    kind: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """MySQL looks no row up by an Any key here, so an index gives it the rows of the other key or of
    the time alone, for each order: 20,000 of them took 14 to 33 s by a key of a few values. Each side
    of these tests is a COALESCE, which no index has, and MySQL hashes both tables. One order, or those
    of a LIMIT, read few prices by an index and all of them without. Under a later RIGHT JOIN MySQL
    hashes no pair of an inner JOIN, so there an index is better than none."""

    region = " and orders.region == price.region" if both else ""
    let = f"let price = {'prices3' if both else 'prices'}"
    let += "\n    let p2 = prices_id" if "p2" in after else ""
    join = f"asof {kind} join price on {KEY}{region} and {TIME}"
    source = asof_query(join, let=let, after=after, connector="mysql") + tail
    source = source.replace(
        "    id: Int\n",
        "    id: Int\n    customer_id: Int\n    o_key = unique(id)\n",
        1,
    )
    shape = f"shape {'Price3' if both else 'Price'}:\n    product_id: "
    source = _with_key_types(source, "Any", "Int").replace(f"{shape}Int", f"{shape}Any")
    if early:
        head, query = source.split("query q:")
        fields = ("id", "customer_id", "product_id", "region", "ordered_at")
        copied = ", ".join(f"{field} = orders.{field}" for field in fields)
        head += f"table early:\n    from orders\n    {early}\n    select {copied}\n\n"
        source = f"{head}query q:{query.replace('orders', 'early')}"
    code, sql = _asof_sql(tmp_path, capsys, source, "mysql")
    assert code == 0, sql
    # The first five results of an INNER JOIN are not those of the first five orders.
    hashed = hashed or bool(tail) and kind == "inner"
    side = "COALESCE({})" if hashed else "{}"
    time, latest = (side.format(x) for x in ("`price`.`valid_from`", _LATEST_TIME))
    assert f"({time} = {latest} AND " in sql
    last = sql[sql.rindex(" AS `price` ON ") :]
    regions = re.findall(r"(\S+) COLLATE \S+ = (\S+) COLLATE", last)
    assert [
        (a.lstrip("(").startswith("COALESCE("), b == side.format("`price`.`region`"))
        for a, b in regions
    ] == ([(hashed, True)] if both else [])


@pytest.mark.parametrize("both", [False, True])
@pytest.mark.parametrize("types", [("Any", "Int"), ("Int", "Any"), ("Any", "Any")])
def test_mysql_hashes_an_any_key_beside_a_number_without_its_bounds(
    types: tuple[str, str],
    both: bool,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """With the bounds of an index beside it, MySQL searches that index for each order."""

    region = " and orders.region == price.region" if both else ""
    join = f"asof left join price on {KEY}{region} and {TIME}"
    let = f"let price = {'prices3' if both else 'prices'}"
    source = asof_query(join, let=let, connector="mysql")
    source = _with_key_types(source, *types).replace(
        "shape Price3:\n    product_id: Int",
        f"shape Price3:\n    product_id: {types[1]}",
    )
    code, sql = _asof_sql(tmp_path, capsys, source, "mysql")
    assert code == 0, sql
    last = sql[sql.rindex(" AS `price` ON ") :]
    assert " <= " not in last and " >= " not in last
    assert f"(COALESCE(`price`.`valid_from`) = COALESCE({_LATEST_TIME}) AND " in last


@pytest.mark.parametrize("form", _FORMS)
@pytest.mark.parametrize(
    "types",
    [
        ("Int", "Decimal(12, 2)"),
        ("Decimal(12, 2)", "Decimal(12, 6)"),
        ("Decimal(38, 3)", "Decimal(65, 30)"),
        ("Decimal(12, 2)", "Decimal(38, 0)"),
        ("Decimal(12, 2)", "Decimal"),
        ("Decimal(38, 0)", "Int"),
        ("Timestamp", "Timestamp"),
        ("Date", "Timestamp"),
        ("Int", "Int"),
    ],
)
def test_mysql_computes_each_key_test_that_an_index_would_round(
    types: tuple[str, str],
    form: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """MySQL looks a key up by the value of the other side in the type of the key, clamps a
    number in the key of a hash JOIN, and then drops the test, so each comparison of two such
    keys has a second one. Two Decimals may need more digits than one column has, as one of more
    than 35 before the point or of unknown digits does: the window can read them, as it leaves
    out the joined rows without an earlier row of their key."""

    source = _with_key_types(_over_table(form), *types)
    code, sql = _asof_sql(tmp_path, capsys, source, "mysql")
    assert code == 0, sql
    assert "`__pietto_later`" not in sql

    def second(earlier: str, joined: str, swapped: bool = False) -> str:
        """The test of a key, whose joined side stands first if `swapped`."""

        sides = [(earlier, True), (joined, types[0] == "Timestamp")]
        sides = sides[::-1] if swapped else sides
        a, b = (side for side, _ in sides)
        if types in {("Int", "Int"), ("Decimal(38, 3)", "Decimal(65, 30)")}:
            return f"({a} = {b})"
        if "Timestamp" in types:
            x, y = (f"CAST({s} AS DATETIME(6))" if cast else s for s, cast in sides)
            return f"({a} = {b} AND {x} = {y})"
        return f"({a} = {b} AND {a} <= {b} AND {a} >= {b})"

    port, price = "`__pietto_asof`.`__pietto_asof_1`", "`price`.`product_id`"
    reach = "`__pietto_reach`.`__pietto_reach_1`"
    tests = [second(reach, price, swapped=True), second(port, price)]
    assert [test for test in tests if sql.count(test) != 1] == []

    postgres = source.replace("mysql.table", "postgres.table")
    code, sql = _asof_sql(tmp_path, capsys, postgres, "postgres")
    # PostgreSQL has each key test once: its COALESCEs give the rows of the window.
    assert code == 0 and not re.search(r"COALESCE\([^()]* = ", sql)
    assert sql.count("COALESCE(") == 3


@pytest.mark.parametrize("after", ["", "\n    left join p2 on p2.id == orders.id"])
@pytest.mark.parametrize("reads", [1, 2, 3])
def test_a_mysql_file_computes_an_asof_relation_of_many_reads_once(
    reads: int, after: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A LIMIT keeps the relation in a table, which serves every read. MySQL would run two
    JOINs again for each row of an outer JOIN that reads them on its nullable side, so there one
    read has it too."""

    names = "abc"[:reads]
    let = "let price = prices" + ("\n    let p2 = prices_id" if after else "")
    priced = asof_query(_ASOF + after, let=let, connector="mysql")
    source = "\n".join(
        [
            priced.replace("query q:", "table priced:"),
            "query r:\n    from orders",
            *(f"    let {n} = priced" for n in names),
            *(f"    left join {n} on {n}.order_id == orders.id" for n in names),
            "    select:\n        id = orders.id",
            *(f"        {n} = {n}.c" for n in names),
            "",
        ]
    )
    code, sql = _asof_sql(tmp_path, capsys, source, "mysql")
    assert code == 0, sql
    assert (sql.count(" OVER ("), sql.count("EXISTS")) == (1, 0)
    kept = "LIMIT 18446744073709551615" in sql
    assert kept == (reads > 1 or bool(after))


def test_a_mysql_file_computes_an_asof_relation_without_a_window_once(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Each relation reads the one before twice. With a copy of its SQL for each read, MySQL would
    search twice as often at each step, and could not store the first relation of three."""

    source = _with_key_types(asof_query(_ASOF, connector="mysql"), "Any", "Int")
    source = source.replace("query q:", "table step0:")
    for step, kind in enumerate(("table", "query"), 1):
        last = f"step{step - 1}"
        source += (
            f"\n{kind} step{step}:\n    from {last}\n    let other = {last}\n"
            f"    left join other on other.order_id == {last}.order_id\n"
            f"    select order_id = {last}.order_id, c = other.c\n"
        )
    code, sql = _asof_sql(tmp_path, capsys, source, "mysql")
    assert code == 0, sql
    every = "LIMIT 18446744073709551615"
    assert sql.count(_LATEST) == 2 and sql.count(f"\nFROM `step0`\n{every}\n") == 2


@pytest.mark.parametrize("joined", [False, True])
@pytest.mark.parametrize(
    "reads",
    [
        ["asof", "left join a on a.id == priced.id"],
        ["asof", "where any(z.id == priced.id for z in priced)"],
        ["asof", *(f"left join {name} on {name}.id == priced.id" for name in "ab")],
        [*(f"left join {name} on {name}.id == priced.id" for name in "ab"), "asof"],
    ],
    ids=["left join", "any", "left joins", "left joins first"],
)
def test_a_mysql_asof_join_beside_other_reads_of_an_asof_relation_reads_it_once(
    reads: list[str],
    joined: bool,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """The bound of its window reads the relation once more. MySQL stores the relation, and all
    reads take its rows."""

    fields = ("id", "product_id", "ordered_at")
    shown = ", ".join(f"{name} = orders.{name}" for name in fields)
    source = asof_query(
        _ASOF + ("\n    left join p2 on p2.id == orders.id" if joined else ""),
        let="let price = prices" + ("\n    let p2 = prices_id" if joined else ""),
        select=f"select {shown}",
        connector="mysql",
    )
    asof = _ASOF.replace("orders", "priced")
    source = (
        source.replace("query q:", "table priced:")
        + "\nquery q:\n    from priced\n    let price = prices\n"
        + "".join(
            f"    let {n} = priced\n" for n in "ab" if f"left join {n} on" in str(reads)
        )
        + "".join(f"    {asof if read == 'asof' else read}\n" for read in reads)
        + "    select id = priced.id, c = price.amount_cents\n"
    )
    code, sql = _asof_sql(tmp_path, capsys, source, "mysql")
    assert code == 0, sql
    assert (sql.count(" OVER ("), sql.count("AS `__pietto_reach`")) == (2, 2)


def _asof_rows(sql: str) -> list[tuple[int, int | None]]:
    """Read the asof JOIN with SQLite, leaving out MySQL's hint and unary COALESCE.
    The declared unique of the prices is false here."""

    if "`" in sql:
        sql = re.sub(r"/\*\+.*?\*/ ", "", sql).replace("COALESCE(", "(")
    sql = sql.replace("LIMIT 18446744073709551615", "")
    with contextlib.closing(sqlite3.connect(":memory:")) as database:
        database.execute("ATTACH ':memory:' AS shop")
        database.execute("CREATE TABLE shop.orders (id, product_id, ordered_at)")
        database.execute(
            "CREATE TABLE shop.prices (product_id, valid_from, amount_cents)"
        )
        database.executemany(
            "INSERT INTO shop.orders VALUES (?, ?, ?)",
            [
                (1, 1, "2026-01-02"),
                (2, 1, "2026-01-02"),
                (3, 1, "2026-01-01"),
                (4, None, "2026-01-05"),
                (5, 1, None),
                (6, 2, "2026-01-05"),
            ],
        )
        database.executemany(
            "INSERT INTO shop.prices VALUES (?, ?, ?)",
            [
                (1, "2026-01-01", 1),
                (1, "2026-01-02", 10),
                (1, "2026-01-02", None),
                (1, "2026-01-03", 99),
                (None, "2026-01-01", 7),
                (2, None, 8),
                (2, "2026-01-06", 9),
            ],
        )
        return sorted(database.execute(sql).fetchall(), key=repr)


_MATCHED = [(1, 10), (1, None), (2, 10), (2, None), (3, 1)]
_TIED = sorted([*_MATCHED, (4, None), (5, None), (6, None)], key=repr)


@pytest.mark.parametrize("form", [*_FORMS, "each"])
@pytest.mark.parametrize("kind", ["left", "inner"])
def test_a_single_file_asof_join_returns_each_tied_latest_row(
    kind: str, form: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = _over_table("window" if form == "each" else form)
    if form == "each":
        source = _with_key_types(source, "Any", "Int")
    source = source.replace("asof left", f"asof {kind}")
    code, sql = _asof_sql(tmp_path, capsys, source, "mysql")
    assert code == 0 and ("`__pietto_later`" in sql) == (form == "each"), sql
    assert _asof_rows(sql) == (_TIED if kind == "left" else sorted(_MATCHED, key=repr))


@pytest.mark.parametrize("later", [False, True], ids=["own", "later query"])
@pytest.mark.parametrize("dialect", [*DIALECTS, "sqlite"])
def test_an_any_over_a_table_of_the_program_stays_behind_an_asof_join(
    dialect: str, later: bool, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A row of `parts` can fail, which no order without a price may bring about: the `asof inner join`
    drops these before the test."""

    at = CANONICAL.index("query order_prices")
    test = "    where not any(part.id == {0}.id for part in parts)\n"
    query = CANONICAL[at:].replace("asof left", "asof inner")
    if later:
        query = query.replace("query order_prices", "table priced")
        query = query.replace("select order_id = orders.id,", "select id = orders.id,")
        query += (
            "\nquery order_prices:\n    from priced\n"
            + test.format("priced")
            + "    select id, price_cents\n"
        )
    else:
        query = query.replace("    select", test.format("orders") + "    select")
    source = (
        CANONICAL[:at]
        + "table shares:\n    from prices\n    select id = product_id, share = 10 / amount_cents\n\n"
        + "table parts:\n    from shares\n    where share > 1\n    select id\n\n"
        + query
    )
    source = source.replace("postgres.table", f"{dialect}.table")
    if dialect == "sqlite":
        source = source.replace('"shop.', '"').replace(": Int", ": Int | None")
        code, sql = _asof_sql(tmp_path, capsys, source, dialect)
        assert code == 0, sql
    else:
        contract = {"contract.json": project_contract(dialect)}
        root = cli_public.project(tmp_path, contract)
        (root / "main.pietto").write_text(source, encoding="utf-8")
        sql = _asof_project(root, dialect)
    side = {"postgres": '"side" <> 0', "mysql": "`side` <> 0"}.get(
        dialect, ".`side` <> 0"
    )
    assert sql.count("EXISTS (") == 1
    assert "EXISTS (" in sql.partition(side)[2]


@pytest.mark.parametrize(
    ("dialect", "field", "reads"),
    [
        *((dialect, "id", 2) for dialect in DIALECTS),
        # The window's reads of the orders, and the FROM of the statement.
        ("sqlite", "product_id", 4),
        # The window does not read the ids, and most of them pass such a test.
        ("sqlite", "id", 1),
    ],
)
def test_the_tests_of_many_later_queries_stand_before_one_asof_join(
    dialect: str,
    field: str,
    reads: int,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """In their order, each once for each read of the orders."""

    steps = 40
    chain = asof_query(_ASOF, connector=dialect).replace("query q:", "table s0:")
    chain = chain.replace("select order_id = orders.id", f"select id = orders.{field}")
    for at in range(steps):
        chain += (
            f"\n{'query q' if at == steps - 1 else f'table s{at + 1}'}:\n    from s{at}\n"
            f"    where id != {at + 100}\n    select id, c\n"
        )
    if dialect == "sqlite":
        chain = chain.replace('"shop.', '"').replace(": Int", ": Int | None")
    code, sql = _asof_sql(tmp_path, capsys, chain, dialect)
    assert code == 0, sql
    found = [int(n) - 100 for n in re.findall(r"<> (1\d\d)\b", sql)]
    assert sorted(found) == sorted([*range(steps)] * reads)
    assert found[:steps] == [*range(steps)]
    # Those that stay are each in a relation of its own.
    between = sql.partition("<> 100")[2].partition("<> 101")[0]
    assert ("SELECT" in between) == (reads == 1)


# A test of the orders, and the ids of those of `_asof_rows` that pass it.
_KEPT_ORDERS = {
    "orders.product_id == 1": {1, 2, 3, 5},
    "orders.id > 2 or orders.product_id == 2": {3, 4, 5, 6},
    "orders.product_id is None and orders.id < 5": {4},
    "any(o.id == orders.product_id and o.id < 2 for o in orders)": {1, 2, 3, 5},
    "not any(o.id == orders.product_id for o in orders)": {4},
}


@pytest.mark.parametrize("later", [False, True], ids=["own", "later query"])
@pytest.mark.parametrize("kind", ["left", "inner"])
@pytest.mark.parametrize("dialect", ["mysql", "sqlite"])
@pytest.mark.parametrize("test", _KEPT_ORDERS)
def test_the_tests_before_an_asof_join_change_no_row(
    test: str,
    dialect: str,
    kind: str,
    later: bool,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Whether or not the SQL can have the test before the window, tied rows and those without a
    match included."""

    where = f"    where {test}\n"
    source = asof_query(
        _ASOF.replace("left", kind),
        after="" if later else where,
        connector=dialect,
    )
    if later:
        shown = "select order_id = orders.id, product_id = orders.product_id"
        source = source.replace("query q:", "table priced:")
        source = source.replace("select order_id = orders.id", shown)
        where = where.replace("orders.id", "priced.order_id")
        where = where.replace("orders.product_id", "priced.product_id")
        source += f"\nquery q:\n    from priced\n{where}    select order_id, c\n"
    if dialect == "sqlite":
        source = source.replace('"shop.', '"').replace(": Int", ": Int | None")
    code, sql = _asof_sql(tmp_path, capsys, source, dialect)
    assert code == 0, sql
    every = _TIED if kind == "left" else _MATCHED
    kept = sorted((row for row in every if row[0] in _KEPT_ORDERS[test]), key=repr)
    assert _asof_rows(sql) == kept


# Two groups of tests that share the key, and one of them in another order.
_SHARED = (
    f"({KEY} and orders.id < 3 and price.amount_cents == 1)"
    f" or (price.amount_cents == 2 and {KEY} and orders.id > 5)"
)


def _or_query(place: str, condition: str, dialect: str) -> str:
    """The orders and their prices, as `CANONICAL` declares them, with an `or` at `place`."""

    at = CANONICAL.index("query order_prices")
    on, where = {"on": (condition, ""), "where": ("", condition)}[place]
    join = f"inner join price on {on}" if on else "cross join price"
    return CANONICAL[:at].replace("postgres.table", f"{dialect}.table") + (
        f"query order_prices:\n    from orders\n    let price = prices\n    {join}\n"
        + (f"    where {where}\n" if where else "")
        + "    select order_id = orders.id, price_cents = price.amount_cents\n"
    )


@pytest.mark.parametrize("dialect", DIALECTS)
@pytest.mark.parametrize("place", ["on", "where"])
def test_mysql_finds_rows_by_the_key_that_each_branch_of_an_or_holds(
    place: str, dialect: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """MySQL joins by no key inside an `or`, and without an index compares every pair of rows.
    PostgreSQL finds the key by itself."""

    source = _or_query(place, _SHARED, dialect)
    contract = {"contract.json": project_contract(dialect)}
    root = cli_public.project(tmp_path / "project", contract)
    (root / "main.pietto").write_text(source, encoding="utf-8")
    code, text = _asof_sql(tmp_path, capsys, source, dialect)
    assert code == 0, text
    key = r'"?\w+"?\."(?:product_id|c\d+)" = "?\w+"?\."(?:product_id|c\d+)"'
    for sql in (_asof_project(root, dialect), text):
        keys = re.findall(_for(dialect, key), sql)
        assert len(keys) == (3 if dialect == "mysql" else 2), sql
        assert len(set(keys)) == 1 and sql.count(" OR ") == 1


@pytest.mark.parametrize(
    "condition",
    [
        f"({KEY} and orders.id < 3) or orders.id > 5",
        f"({KEY} and orders.id + 1 < 3) or ({KEY} and orders.id > 5)",
        f"{KEY} and (orders.id < 3 or price.amount_cents == 1)",
        f"(({KEY} and orders.id < 3) or ({KEY} and orders.id > 5)) and orders.id + 1 > 3",
    ],
    ids=["one branch", "a sum", "outside", "beside a sum"],
)
def test_mysql_repeats_no_other_test_beside_an_or(
    condition: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A test of one branch alone decides nothing. One that can fail stays where it is, and beside
    it nothing moves: MySQL could then run it for rows that another test drops."""

    source = _or_query("where", condition, "mysql")
    code, sql = _asof_sql(tmp_path, capsys, source, "mysql")
    assert code == 0, sql
    assert sql.count("`product_id` = ") == condition.count(KEY)


@pytest.mark.parametrize("count", [10, 2_900])
def test_a_mysql_project_past_a_limit_repeats_no_test_beside_an_or(
    count: int, tmp_path: Path
) -> None:
    """The document with the shared list a third time would pass its limit."""

    ids = ", ".join(str(10_000_000 + n) for n in range(count))
    shared = f"{KEY} and orders.id in ({ids})"
    source = _or_query(
        "where",
        f"({shared} and price.amount_cents == 1) or ({shared} and price.amount_cents == 2)",
        "mysql",
    )
    root = cli_public.project(tmp_path, {"contract.json": project_contract("mysql")})
    (root / "main.pietto").write_text(source, encoding="utf-8")
    assert _asof_project(root, "mysql").count("10000007") == (3 if count == 10 else 2)


@pytest.mark.parametrize("place", ["on", "where"])
def test_a_sqlite_file_gives_each_input_the_tests_that_an_or_makes_of_it(
    place: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = _or_query(place, _SHARED, "sqlite").replace('"shop.', '"')
    code, sql = _asof_sql(tmp_path, capsys, source, "sqlite")
    assert code == 0, sql
    assert sql.count("`orders`.`product_id` = `price`.`product_id`") == 3
    assert "(`orders`.`id` < 3) OR (`orders`.`id` > 5)" in sql
    assert "(`price`.`amount_cents` = 1) OR (`price`.`amount_cents` = 2)" in sql


@pytest.mark.parametrize("dialect", DIALECTS)
def test_the_replay_refuses_another_stage_of_first_tests(
    tmp_path: Path, dialect: str
) -> None:
    root = cli_public.project(tmp_path, {"contract.json": project_contract(dialect)})
    source = CANONICAL.replace("postgres.table", f"{dialect}.table").replace(
        "    select", "    where orders.id > 3 and price.amount_cents < 5\n    select"
    )
    (root / "main.pietto").write_text(source, encoding="utf-8")
    text = _asof_document(root, dialect)
    for old, new in (
        ('"f0" AS (', '"f0" AS ( '),
        ('"m0"."id" AS "id"', '"m0"."id" AS "ix"'),
        ('"m0"."id" AS "id"', '"m0"."ordered_at" AS "id"'),
        ('AS "m0" WHERE (', 'AS "m0" WHERE  '),
        ('("m0"."id" > ', '("m0"."id" < '),
        ('("m0"."id" > ', '("m0"."product_id" > '),
    ):
        old, new = (
            json.dumps(_for(dialect, part))[1:-1].encode() for part in (old, new)
        )
        assert text.count(old) == 1, old
        with pytest.raises(ValueError):
            emission_public.decode_public(text.replace(old, new))


@pytest.mark.parametrize("kind", ["left", "inner"])
@pytest.mark.parametrize("dialect", DIALECTS)
def test_a_file_computes_each_asof_join_of_a_chain_once(
    kind: str,
    dialect: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Each window reads the step before it twice. PostgreSQL stores a relation that a statement
    reads twice, and a LIMIT has MySQL store it: merged, it would run again for each read, which
    would double the work of the steps below at each step."""

    for steps in (2, 4, 5, 7):
        source = _asof_chain(steps, kind, connector=dialect)
        code, sql = _asof_sql(tmp_path, capsys, source, dialect)
        assert code == 0 and (sql.count(" OVER ("), sql.count("EXISTS")) == (steps, 0)
        assert sql.count(_for(dialect, ') AS "__pietto_reach" ON ')) == steps
        for step in range(1, steps):
            name = _for(dialect, f'FROM "f{step}"')
            assert sql.count(name) == 2
            if dialect == "mysql":
                every = "\nLIMIT 18446744073709551615\n"
                assert sql.count(name + every) == 2
                body = sql.split(f"`f{step}` AS (\n")[1].split("\nSELECT /*")[0]
                assert f"{every}),\n`f{step + 1}`" in body or body.endswith(f"{every})")


def test_mysql_nests_the_windows_of_a_file_as_deep_as_it_can(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """MySQL takes 64 SELECTs inside one another. A window over every joined row needs fewer than
    one with a bound, the latest time of each row fewer than each, and a LIMIT that comes before
    the window one more. Only as many steps as must do without a window. No chain of up to 62
    steps is refused for its asof JOINs."""

    forms = {}
    chains = (0, 10), (0, 16), (0, 17), (0, 40), (0, 62), (9, 8), (9, 32), (9, 40)
    for limit, steps in chains:
        source = _asof_chain(steps, "left", limit, "mysql")
        code, sql = _asof_sql(tmp_path, capsys, source, "mysql")
        assert code == 0, sql
        assert "EXISTS" not in sql
        # By an index MySQL runs the subquery of an ON once more with `=` than with `<=>`.
        assert sql.count(" OVER (") + sql.count(f" <=> {_LATEST}") == steps
        forms[limit, steps] = (
            sql.count(" OVER ("),
            "`__pietto_reach`" in sql,
            "`__pietto_first`" in sql,
        )
    assert forms == {
        (0, 10): (10, True, False),
        (0, 16): (16, False, False),
        (0, 17): (15, False, False),
        (0, 40): (7, False, False),
        (0, 62): (0, False, False),
        (9, 8): (8, True, True),
        (9, 32): (0, False, True),
        (9, 40): (7, False, False),
    }


def test_mysql_leaves_out_windows_where_it_would_copy_a_chain_too_often(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """MySQL writes a step again for each of its reads, here two, and a statement has at most 30,000
    SELECTs so, a JOIN as ten. It writes the first step most often, which has three more JOINs."""

    source = _asof_chain(10, "left", 0, "mysql")
    joins = "".join(
        f"    let p{n} = prices\n    left join p{n} on p{n}.product_id == orders.product_id"
        f" and p{n}.valid_from == orders.ordered_at\n"
        for n in range(3)
    )
    source = source.replace("    from orders\n", f"    from orders\n{joins}", 1)
    again = r"    where any(z.id == \1.id for z in \1)\n\g<0>"
    source = re.sub(r"    select:\n        id = (\w+)\.id\n", again, source)
    code, sql = _asof_sql(tmp_path, capsys, source, "mysql")
    assert code == 0, sql
    assert (sql.count(" OVER ("), sql.count(f" <=> {_LATEST}")) == (6, 4)


@pytest.mark.parametrize(
    "steps, plain, bound", [(10, 0, True), (10, 3, False), (11, 0, False)]
)
def test_mysql_leaves_out_bounds_where_it_would_parse_a_chain_too_often(
    steps: int,
    plain: int,
    bound: bool,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """MySQL parses a step again for each of its reads but the first, and 8.4.13 answers a statement
    of more than 1,024 such reads with error 4169. A bound reads the step before it once more."""

    fields = "id", "product_id", "ordered_at"
    source, last = asof_query("", connector="mysql").split("\nquery q:")[0], "orders"
    for step in range(1, steps + 1):
        shown = ", ".join(f"{name} = {last}.{name}" for name in fields)
        source += f"\ntable f{step}:\n    from {last}\n    let price = prices\n"
        source += f"    {_ASOF.replace('orders', last)}\n    select {shown}\n"
        last = f"f{step}"
        if plain and step % plain == 0:
            shown = ", ".join(f"{name} = {last}.{name}" for name in fields)
            source += f"\ntable g{step}:\n    from {last}\n    select {shown}\n"
            last = f"g{step}"
    source += f"\nquery q:\n    from {last}\n    select id = {last}.id\n"
    code, sql = _asof_sql(tmp_path, capsys, source, "mysql")
    assert code == 0, sql
    assert sql.count(" OVER (") == steps
    assert ("`__pietto_reach`" in sql) == bound


@pytest.mark.parametrize(
    ("test", "coalesced"),
    [
        ('{0}region == "north"', True),
        ("coalesce({0}product_id <= 5, False)", True),
        ('{0}region != "north"', False),
        ("{0}product_id <= 5", False),
        (None, False),
    ],
)
@pytest.mark.parametrize("place", ["where", "table"])
def test_mysql_reads_the_latest_time_before_an_asof_join_from_the_rows(
    place: str,
    test: str | None,
    coalesced: bool,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """The bound of the window is the MAX of each key, which MySQL can take from the wrong key of an
    index, as that of `North` where the collation of the column takes it for `north`."""

    source = asof_query(_ASOF, connector="mysql")
    if test is not None and place == "where":
        after = f"    where {test.format('orders.')}\n"
        source = asof_query(_ASOF, connector="mysql", after=after)
    elif test is not None:
        fields = "id, product_id, region, ordered_at"
        table = f"table few:\n    from orders\n    where {test.format('')}\n    select {fields}\n"
        head, query = source.split("\nquery q:")
        source = f"{head}\n{table}\nquery q:{query.replace('orders', 'few')}"
    code, sql = _asof_sql(tmp_path, capsys, source, "mysql")
    assert code == 0, sql
    [latest] = re.findall(r"MAX\((\S+)\) AS `__pietto_reach_t`", sql)
    assert latest.startswith("COALESCE(") == coalesced


def test_mysql_reads_the_latest_time_of_all_rows_before_an_asof_join_by_its_type(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Without a key MySQL looks the MAX up. A range up to `now()` gives none over a column that holds
    whole seconds, and then no row would find a rate."""

    join = "asof left join rate on orders.ordered_at >= rate.valid_from"
    for test, coalesced in (
        ('"2024-01-01 00:00:00" <= orders.ordered_at <= now()', True),
        ('orders.ordered_at >= "2024-01-01 00:00:00"', False),
        ('orders.region == "north"', False),
    ):
        source = asof_query(
            join,
            let="let rate = rates",
            after=f"    where {test}\n",
            select="select order_id = orders.id, c = rate.amount_cents",
            connector="mysql",
        )
        code, sql = _asof_sql(tmp_path, capsys, source, "mysql")
        assert code == 0, sql
        [latest] = re.findall(r"MAX\((\S+)\) AS `__pietto_reach_t`", sql)
        assert latest.startswith("COALESCE(") == coalesced


@pytest.mark.parametrize("two", [False, True])
def test_mysql_stores_a_table_that_gives_two_asof_keys_one_constant(
    two: bool, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Once it has merged the table, MySQL groups the last times by one of the two keys alone,
    though a LEFT JOIN can leave either of them None."""

    keys = "one.k == price.product_id" + (
        " and two.k == price.amount_cents" if two else ""
    )
    source = asof_query(
        "left join one on one.id == orders.id\n"
        "    left join two on two.id == orders.product_id\n"
        f"    asof left join price on {keys} and orders.ordered_at >= price.valid_from",
        let="let price = prices\n    let one = ones\n    let two = ones",
        connector="mysql",
    )
    table = "table ones:\n    from prices_id\n    select id, k = 1\n\n"
    source = source.replace("query q:", table + "query q:")
    code, sql = _asof_sql(tmp_path, capsys, source, "mysql")
    assert code == 0 and ("LIMIT 18446744073709551615" in sql) == two, sql


def test_mysql_stores_a_step_of_a_deep_chain_without_a_window(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The first 33 of 40 steps have no window. One value of them grows with each step until
    MySQL must store a step, and the statement of that says so of every step again."""

    def doubled(item: re.Match[str]) -> str:
        value = f"{item[1]}.{'id' if item[1] == 'orders' else 'x'}"
        return f"{item[0]}        x = {value} + {value}\n"

    source = _asof_chain(40, "left", 0, "mysql")
    source = re.sub(r"        id = (\w+)\.id\n", doubled, source)
    code, sql = _asof_sql(tmp_path, capsys, source, "mysql")
    assert code == 0, sql
    assert (sql.count(" OVER ("), sql.count(_LATEST)) == (7, 33)
    assert "LIMIT 18446744073709551615" in sql


@pytest.mark.parametrize("again", ["left join", "any", "not any"])
def test_mysql_reads_a_table_again_that_leads_to_an_asof_join(
    again: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """`last` reads `daily`, and so does the query, and the bound of the window reads `last`
    once more: MySQL stores both."""

    test = "d.product_id == last.product_id and d.ordered_at == last.ordered_at"
    let, join, where = "", "", f"    where {again}({test} for d in daily)\n"
    if again == "left join":
        let, join, where = "    let d = daily\n", f"    left join d on {test}\n", ""
    shapes = asof_query(_ASOF, connector="mysql").split("\nquery q:")[0]
    source = f"""{shapes}
table daily:
    from orders
    group by orders.product_id, orders.ordered_at
    select product_id = orders.product_id, ordered_at = orders.ordered_at, n = count()

table last:
    from daily
    group by daily.product_id
    select product_id = daily.product_id, ordered_at = max(daily.ordered_at)

query q:
    from last
    let price = prices
{let}    {_ASOF.replace("orders.", "last.")}
{join}{where}    select product_id = last.product_id, c = price.amount_cents
"""
    code, sql = _asof_sql(tmp_path, capsys, source, "mysql")
    assert code == 0, sql
    assert sql.count(" OVER (") == 1 and _LATEST not in sql
    assert sql.count("AS `__pietto_reach`") == 1


@pytest.mark.parametrize(
    "beside, read, stored, windows",
    [
        ("left join", "last", True, 2),
        ("on", "last", True, 2),
        ("on", "last", False, 2),
        ("on", "daily", True, 1),
    ],
)
def test_mysql_bounds_a_window_beside_an_any_that_reads_a_stored_relation(
    beside: str,
    read: str,
    stored: bool,
    windows: int,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """The bound of a window reads the rows before the asof JOIN again, with an `any` of their
    JOINs but without one of the `where`."""

    shapes = asof_query(_ASOF, connector="mysql").split("\nquery q:")[0]
    test = "d.product_id == orders.product_id"
    earlier, later = "", f"    left join d on {test}\n"
    if beside == "on":
        test = f"{test} and any({test} for d in {read})"
        earlier, later = f"    left join d on {test}\n", ""
    source = f"""{shapes}
table daily:
    from orders
{"    group by orders.product_id, orders.ordered_at" if stored else ""}
    select product_id = orders.product_id, ordered_at = orders.ordered_at, n = {"count()" if stored else 1}

table last:
    from daily
    let price = prices
    let again = daily
    left join again on again.product_id == daily.product_id
    {_ASOF.replace("orders.", "daily.")}
    select product_id = daily.product_id, n = again.n, c = price.amount_cents

query q:
    from orders
    let price = prices
    let d = {"prices" if beside == "on" else read}
{earlier}    {_ASOF}
{later}    where any(e.product_id == orders.product_id for e in {read})
    select product_id = orders.product_id, c = price.amount_cents
"""
    code, sql = _asof_sql(tmp_path, capsys, source, "mysql")
    assert code == 0, sql
    assert sql.count(" OVER (") == windows
    assert sql.count(") AS `__pietto_reach`") == windows
    # Each read of an asof relation takes the rows that MySQL stored once.
    shared = "\nFROM `last`\nLIMIT 18446744073709551615\n"
    assert sql.count(shared) == (0 if read == "daily" else 3 if beside == "on" else 2)


def test_the_sql_of_many_stored_tables_beside_asof_joins_costs_no_more_for_each(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Each asof JOIN here reads a table that MySQL stores and the same query reads again. All of
    them take another window at once: one at a time, each would write the statement again."""

    def seconds(count: int) -> float:
        source = _asof_chain(1, "left", 9, "mysql").split("query order_prices")[0]
        level = []
        for at in range(count):
            select = (
                "id = {0}.id, product_id = {0}.product_id, ordered_at = {0}.ordered_at"
            )
            source += (
                f"table s{at}:\n    from orders\n    select {select.format('orders')}\n"
                f"    order by orders.id\n    limit 10\n"
                f"table p{at}:\n    from s{at}\n    let price = prices\n    let x = s{at}\n"
                f"    asof left join price on s{at}.product_id == price.product_id"
                f" and s{at}.ordered_at >= price.valid_from\n"
                f"    left join x on x.id == s{at}.id\n    select id = s{at}.id\n"
            )
            level.append(f"p{at}")
        while len(level) > 1:
            parts, level = [level[at : at + 6] for at in range(0, len(level), 6)], []
            for first, *others in parts:
                name = f"g{len(source)}"
                source += (
                    f"table {name}:\n    from {first}\n"
                    + "".join(
                        f"    let r{at} = {other}\n    inner join r{at} on r{at}.id == {first}.id\n"
                        for at, other in enumerate(others)
                    )
                    + f"    select id = {first}.id\n"
                )
                level.append(name)
        start = process_time()
        code, sql = _asof_sql(tmp_path, capsys, source, "mysql")
        used = process_time() - start
        assert code == 0 and (sql.count(" OVER ("), sql.count("EXISTS")) == (count, 0)
        return used

    # Windows counts this clock in steps of 1/64 s, so one emission can read as 0.
    assert seconds(96) < 12 * max(1 / 64, *(seconds(24) for _ in range(3)))


_TABLE = "select id = orders.id, product_id = orders.product_id, price_cents = price.amount_cents"


@pytest.mark.parametrize("kind", ["left", "inner"])
@pytest.mark.parametrize(
    "after, reader, opaque, stored",
    [
        ("", "", 0, (0, 0, 0)),
        ("where price.amount_cents + 0 == price.amount_cents", "", 1, (0, 0, 0)),
        ("left join p2 on p2.id == orders.id", "", 0, (1, 0, 0)),
        ("where any(p.id == price.amount_cents for p in prices_id)", "", 0, (1, 0, 0)),
        ("", "where priced.price_cents + 0 == priced.price_cents", 0, (0, 0, 1)),
        ("", "group by priced.product_id", 0, (0, 0, 1)),
        ("", "let p = prices_id\n    left join p on priced.id == p.id", 0, (0, 1, 0)),
        ("", "where any(p.id == priced.id for p in prices_id)", 0, (0, 1, 0)),
    ],
    ids=[
        "alone",
        "test",
        "join",
        "any",
        "query",
        "groups",
        "later join",
        "later any",
    ],
)
def test_postgresql_computes_the_window_of_a_file_asof_join_once(
    after: str,
    reader: str,
    opaque: int,
    stored: tuple[int, int, int],
    kind: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """PostgreSQL would compute the window again for each row of another input that it reads first:
    of the prices, if the asof JOIN could be an INNER one, or of a later input. So the asof JOIN
    is a LEFT one, whose test of the prices PostgreSQL does not see through. It stores what a
    JOIN or an `any` reads after it, and no later test of a query passes OFFSET."""

    source = asof_query(
        f"{_ASOF.replace('left', kind)}\n    {after}".rstrip(),
        let="let price = prices" + ("\n    let p2 = prices_id" * ("p2" in after)),
        select=_TABLE,
    )
    if reader:
        shown = (
            "product_id = priced.product_id, n = count()"
            if "group" in reader
            else "id = priced.id"
        )
        source = source.replace("\nquery q:", "\ntable priced:")
        source += f"\nquery q:\n    from priced\n    {reader}\n    select {shown}\n"
    code, sql = _asof_sql(tmp_path, capsys, source, "postgres")
    assert code == 0 and sql.count(" OVER (") == 1, sql
    window = 'WITH "__pietto_asof" AS MATERIALIZED (\nSELECT "__pietto_asof_0"'
    forms = (window, 'WITH "priced" AS MATERIALIZED (', "\nOFFSET 0\n)")
    assert tuple(map(sql.count, forms)) == stored
    assert '\nLEFT JOIN "shop"."prices" AS "price"' in sql
    assert sql.count(_opaque('"price"."valid_from" IS NOT NULL')) == (kind == "inner")
    # Two more give the side of each row of the window.
    assert sql.count("CASE WHEN ") == 2 + opaque + (kind == "inner")


@pytest.mark.parametrize("later", ["right", "full"])
def test_an_asof_inner_join_before_a_right_join_loses_none_of_its_rows(
    later: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A test in the WHERE would drop the later rows that no order matches, so the asof JOIN stays
    an INNER one there, over a stored window."""

    source = asof_query(
        f"{_ASOF.replace('left', 'inner')}\n    {later} join p2 on p2.id == orders.id",
        let="let price = prices\n    let p2 = prices_id",
    )
    code, sql = _asof_sql(tmp_path, capsys, source, "postgres")
    assert code == 0, sql
    assert '\nINNER JOIN "shop"."prices" AS "price"' in sql
    assert 'WITH "__pietto_asof" AS MATERIALIZED (' in sql
    # The sides of the window's rows have the only two.
    assert sql.count("CASE WHEN ") == 2


@pytest.mark.parametrize(
    "kinds, read, wide",
    [
        (["Json"], 1, True),
        (["Json"], 0, False),
        (["Any"], 1, True),
        (["Bytes"] * 4, 4, True),
        (["Bytes"] * 4, 3, False),
        (["Text"] * 4, 4, True),
        (["Text", "Text", "Bytes", "Bytes"], 4, True),
        (["Text", "Text", "Bytes", "Bytes"], 3, False),
    ],
)
def test_a_mysql_file_asof_join_sorts_documents_of_its_earlier_rows_by_position(
    kinds: list[str],
    read: int,
    wide: bool,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """The window sorts the fields of the earlier rows that the query reads. MySQL refuses to sort
    a row that is larger than its sort buffer (error 1038), as documents, or more than three texts
    or BLOBs, can make it, but not where a column can hold more than 70,000 bytes: it sorts the
    position of such a row. A search for each row would compare all rows of a key without an
    index."""

    names = [f"wide{n}" for n in range(len(kinds))]
    fields = "".join(f"    {n}: {kind}\n" for n, kind in zip(names, kinds, strict=True))
    shown = "".join(f", {name} = orders.{name}" for name in names[:read])
    source = asof_query(
        _ASOF, select=f"select order_id = orders.id{shown}", connector="mysql"
    ).replace("    ordered_at: Timestamp\n", f"    ordered_at: Timestamp\n{fields}", 1)
    code, sql = _asof_sql(tmp_path, capsys, source, "mysql")
    assert code == 0, sql
    assert sql.count(" OVER (") == 1 and _LATEST not in sql and "EXISTS" not in sql
    column = ", CAST(NULL AS CHAR(100000)) AS `wide`"
    assert sql.count(column) == wide and sql.count("`wide`") == 2 * wide


_BY_ID = "    order by orders.id\n    limit 20\n"


@pytest.mark.parametrize("dialect", DIALECTS)
@pytest.mark.parametrize(
    "where, after, moved, kept",
    [
        (
            "orders.id == 42 and price.amount_cents > 3 and orders.product_id != 7",
            "",
            '("orders"."id" = 42) AND ("orders"."product_id" <> 7)',
            '"price"."amount_cents" > 3',
        ),
        ("orders.id == 42", "", '"orders"."id" = 42', ""),
        ("orders.id == price.product_id", "", "", "{id} = {price}"),
        # A RIGHT JOIN also returns rows that the test would not remove.
        ("orders.id == 42", "right join p2 on p2.id == orders.id", "", "{id} = 42"),
    ],
    ids=["split", "all", "both sides", "right join"],
)
def test_an_asof_join_tests_its_earlier_rows_before_the_window(
    where: str,
    after: str,
    moved: str,
    kept: str,
    dialect: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """A query for a few orders does the work of a few: both reads of the window have the test."""

    source = asof_query(
        "\n    ".join([_ASOF, after]).rstrip(),
        let="let price = prices" + ("\n    let p2 = prices_id" if after else ""),
        after=f"    where {where}\n",
        connector=dialect,
    )
    code, sql = _asof_sql(tmp_path, capsys, source, dialect)
    assert code == 0, sql
    earlier = _ORDERS + (f"\nWHERE {moved}" if moved else "")
    joined = '"shop"."prices" AS "price"'
    rows = _latest_rows(dialect, "left", earlier, joined, once=bool(after))
    assert sql.count(rows) == 1
    kept = kept.format(
        id='"__pietto_asof"."__pietto_asof_0"', price='"price"."product_id"'
    )
    if dialect == "postgres" and '"price"' in kept:
        kept = _opaque(kept)
    _, _, rest = sql.partition(rows)
    assert rest.partition("WHERE ")[2] == _for(dialect, kept)


@pytest.mark.parametrize("dialect", DIALECTS)
@pytest.mark.parametrize("both", [False, True])
def test_an_any_of_the_earlier_rows_stands_before_the_window(
    both: bool, dialect: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """MySQL has rules of its own for the `any` that it runs, so there the orders that pass it are a
    relation of their own."""

    price = " and p.valid_from == price.valid_from" if both else ""
    source = asof_query(
        _ASOF,
        after=f"    where not any(p.id == orders.id{price} for p in prices_id)\n",
        connector=dialect,
    )
    code, sql = _asof_sql(tmp_path, capsys, source, dialect)
    assert code == 0, sql
    before, _, after = sql.partition(_for(dialect, 'AS "__pietto_rows"'))
    assert (before.count("EXISTS ("), after.count("EXISTS (")) == (not both, both)
    apart = dialect == "mysql" and not both
    assert sql.startswith("WITH `__pietto_first` AS (") == apart
    if dialect == "postgres" and not both:
        value = '"_pietto_value_1"'
        test = f'FROM "shop"."prices_id" AS {value} WHERE {value}."id" = "orders"."id"'
        earlier = f"{_ORDERS}\nWHERE NOT EXISTS (SELECT 1 {test})"
        assert sql.endswith(
            _latest_rows(dialect, "left", earlier, '"shop"."prices" AS "price"')
        )


@pytest.mark.parametrize("dialect", DIALECTS)
def test_a_window_test_behind_an_any_of_the_earlier_rows_stands_in_the_query_alone(
    dialect: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The orders that pass the `any` are read before the JOIN, where no price could sort them."""
    source = asof_query(
        _ASOF,
        after="    where any(p.id == orders.id for p in prices_id)\n",
        connector=dialect,
    )
    source += (
        "    qualify row_number() window(order by price.amount_cents, orders.id) == 1\n"
    )
    code, sql = _asof_sql(tmp_path, capsys, source, dialect)
    assert code == 0, sql
    assert sql.count("ROW_NUMBER() OVER (") == sql.count("EXISTS (") == 1
    assert sql.startswith("WITH `__pietto_first` AS (") == (dialect == "mysql")


@pytest.mark.parametrize("read", ["any", "from", "join", "all", "asof"])
def test_postgres_stores_the_rows_before_a_window_once(
    read: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The window reads the rows before its JOIN twice. PostgreSQL stores a table of two reads and
    computes all its rows, also where a test of the reader keeps a few. So the window stores the
    rows that stay, and PostgreSQL merges the table into its one read. Where all stay (`all`) it
    stores the table itself, once for both reads, as it does in any case one that has an asof
    JOIN (`asof`)."""

    asof, let, where = _ASOF, "let price = prices", "    where orders.id == 42"
    if read == "any":
        where += " and any(e.id == orders.id for e in early)"
    elif read == "join":
        let += "\n    let e = early"
        asof = f"inner join e on e.id == orders.id\n    {asof}"
    head, query = asof_query(asof, let=let, after=f"{where}\n").split("query q:")
    if read in {"from", "all", "asof"}:
        query = query.replace("orders", "early")
    if read == "all":
        query = query.replace("    where early.id == 42\n", "")
    head = head.replace("    id: Int\n", "    id: Int\n    o_key = unique(id)\n", 1)
    fields = "orders.id, orders.product_id, orders.ordered_at"
    early, last = f"    group by {fields}\n", "n = count()"
    if read == "asof":
        early, last = f"    let price = prices\n    {_ASOF}\n", "n = price.amount_cents"
    source = (
        f"{head}table early:\n    from orders\n{early}    select id = orders.id,"
        f" product_id = orders.product_id, ordered_at = orders.ordered_at, {last}\n\n"
        f"query q:{query}"
    )
    code, sql = _asof_sql(tmp_path, capsys, source, "postgres")
    assert code == 0 and '"early" AS ' in sql, sql
    stored = 'FROM (\nWITH "__pietto_asof" AS MATERIALIZED (\nSELECT "'
    reads = sql.count('FROM "early"') + sql.count('JOIN "early"')
    twice = read in {"all", "asof"}
    assert (sql.count(stored), reads) == ((0, 2) if twice else (1, 1))


_ANY_ORDER = " and any(p.id == orders.id for p in prices_id)"
_P2_KEY = "let p2 = prices_id\n    inner join p2 on p2.id == orders.product_id"


@pytest.mark.parametrize(
    "let, where, held",
    [
        ("", "orders.product_id == 7" + _ANY_ORDER, "{} = 7"),
        ("", "7 == orders.product_id" + _ANY_ORDER, "7 = {}"),
        ("", "orders.product_id in (7, 8)", "{} IN (7, 8)"),
        ("", "orders.product_id > 7", "{} > 7"),
        ("", "3 < orders.product_id < 9" + _ANY_ORDER, "(3 < {}) AND ({} < 9)"),
        ("", "3 <= orders.product_id <= 9", "{} BETWEEN 3 AND 9"),
        (_P2_KEY, "3 <= p2.id <= 9" + _ANY_ORDER, ""),
        (_P2_KEY + " and p2.id == 7", "orders.id > 0" + _ANY_ORDER, "{} = 7"),
        (_P2_KEY, "p2.id == 7" + _ANY_ORDER, "{} = 7"),
        (_P2_KEY, "p2.id in (7, 8)" + _ANY_ORDER, "{} IN (7, 8)"),
        # An equal column can have another collation, and so another order.
        (_P2_KEY, "p2.id > 7" + _ANY_ORDER, ""),
        (_P2_KEY.replace("inner", "left"), "orders.id > 0" + _ANY_ORDER, ""),
        (_P2_KEY.replace("inner", "left") + " and p2.id == 7", "any", ""),
        # The same column of the source, but of another row.
        (
            "let p2 = orders\n    inner join p2 on orders.id == p2.product_id"
            " and p2.product_id == 7",
            "orders.id > 0" + _ANY_ORDER,
            "",
        ),
        ("", "orders.id == 42" + _ANY_ORDER, ""),
        ("", "orders.product_id + 0 == 7" + _ANY_ORDER, ""),
        ("", "(orders.product_id == 7 or orders.id == 42)" + _ANY_ORDER, ""),
    ],
)
def test_postgres_tests_a_key_again_among_the_stored_rows_of_a_window(
    let: str,
    where: str,
    held: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """PostgreSQL reads no key of a stored row before it plans, so it expects those of the whole
    column, and with them every joined row, where the rows have one key."""

    where = _ANY_ORDER.removeprefix(" and ") if where == "any" else where
    let = "\n    ".join(["let price = prices", let]).rstrip()
    source = asof_query(_ASOF, let=let, after=f"    where {where}\n")
    code, sql = _asof_sql(tmp_path, capsys, source, "postgres")
    assert code == 0, sql
    reach = re.findall(r'\nFROM "__pietto_asof"\n(?:WHERE (.*)\n)?GROUP BY "k1"\n', sql)
    assert reach == [held.replace("{}", '"__pietto_asof"."k1"')]


@pytest.mark.parametrize("read", ["where", "on", "table"])
@pytest.mark.parametrize(
    "declared, test, held",
    [
        ("Int", "{} == 7", "{} = 7"),
        ("Decimal", "{} == 1.5", "{} = 1.5"),
        ("Date", '{} == "2026-03-08"', "{} = '2026-03-08'"),
        ("UUID", f'{{}} == "{UUID(int=7)}"', f"{{}} = '{UUID(int=7)}'"),
        # A collation that takes 'a' and 'A' for equal, of the tested column alone.
        ("Text", '{} == "a"', ""),
        ("Text", '{} in ("a", "b")', ""),
        ("Status", '{} == "open"', ""),
        # The bigint 9007199254740993 equals the double precision 9007199254740992.
        ("Any", "{} == 9007199254740992", ""),
        # An hour that a time zone leaves out equals the one after it, of a column with a zone.
        ("Timestamp", '{} == "2026-03-08 03:30:00"', ""),
    ],
)
def test_postgres_tests_a_key_again_by_an_equal_field_of_one_equality(
    declared: str,
    test: str,
    held: str,
    read: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """A test of a field that equals the key holds for the key only where the columns of the type
    compare alike: else an order whose key fails it lost its price."""

    row = "same" if read == "on" else "orders"
    equal = f"{row}.other == orders.product_id and {test.format(f'{row}.other')}"
    rows, table, join, where = "orders", "", "", ""
    if read == "table":
        table = f"table early:\n    from orders\n    where {equal}\n"
        table += "    select id, product_id, ordered_at\n\n"
        rows = "early"
    elif read == "on":
        join = "    let same = orders\n"
        join += f"    inner join same on same.id == orders.id and {equal}\n"
    else:
        where = f" and {equal}"
    source = f"""enum Status: open, closed

shape Order:
    id: Int
    product_id: {declared}
    other: {declared}
    ordered_at: Timestamp

shape Price:
    product_id: {declared}
    valid_from: Timestamp
    amount_cents: Int
    price_key = unique(product_id, valid_from)

source orders: Order = postgres.table("shop.orders")
source prices: Price = postgres.table("shop.prices")

{table}query q:
    from {rows}
    let price = prices
{join}    {_ASOF.replace("orders", rows)}
    where any(p.valid_from > {rows}.ordered_at for p in prices){where}
    select id = {rows}.id, cents = price.amount_cents
"""
    code, sql = _asof_sql(tmp_path, capsys, source, "postgres")
    assert code == 0, sql
    reach = re.findall(r'\nFROM "__pietto_asof"\n(?:WHERE (.*)\n)?GROUP BY "k1"\n', sql)
    assert reach == [held.replace("{}", '"__pietto_asof"."k1"')]


_TABLE_TESTS = [
    ("    where orders.product_id == 7\n", "", "{} = 7"),
    ("    where orders.product_id > 7\n", "", "{} > 7"),
    ("    where orders.product_id in (7, 8)\n", "", "{} IN (7, 8)"),
    ("    where orders.product_id == 7\n", "early.id > 3", "{} = 7"),
    ("    where orders.id == 42\n", "", ""),
    ("", "", ""),
    # The test of its reader stands in a table with an asof JOIN, before that JOIN; one that can fail
    # stays with each read of the table, which PostgreSQL stores whole.
    ("asof", "early.id > 3", "{} = 7"),
    (
        "asof",
        "early.id + 1 > 3",
        '((CAST("early"."id" AS bigint) + 1) > 3) AND ({} = 7)',
    ),
    ("asof", "early.product_id < 9", "({} < 9) AND ({} = 7)"),
]


@pytest.mark.parametrize(
    "early, where, held, through",
    [
        (*case, through)
        for case in _TABLE_TESTS
        for through in (False, True)
        if not (through and case[0] == "asof")
    ],
)
def test_postgres_tests_a_key_again_that_a_table_of_the_file_has_tested(
    early: str,
    where: str,
    held: str,
    through: bool,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """It sees no test inside a table that the window reads twice, as it stores that one."""

    if early == "asof":
        early = (
            f"    let price = prices\n    {_ASOF}\n    where orders.product_id == 7\n"
        )
    after = f"    where {where}\n" if where else ""
    head, query = asof_query(_ASOF, after=after).split("query q:")

    def table(name: str, source: str, tests: str) -> str:
        fields = ("id", "product_id", "ordered_at")
        copied = ", ".join(f"{field} = {source}.{field}" for field in fields)
        return f"table {name}:\n    from {source}\n{tests}    select {copied}\n\n"

    tables = table("first" if through else "early", "orders", early)
    tables += table("early", "first", "") if through else ""
    source = head + tables + "query q:" + query.replace("orders", "early")
    code, sql = _asof_sql(tmp_path, capsys, source, "postgres")
    assert code == 0, sql
    reach = r'\nFROM "(\w+)"(?: AS "early")?\n(?:WHERE (.*)\n)?GROUP BY (.*)\n\) AS "__pietto_reach"'
    *_, (rows, test, key) = re.findall(reach, sql)
    assert (rows == "__pietto_asof") == (key == '"k1"')
    key = '"__pietto_asof"."k1"' if key == '"k1"' else key
    assert test == held.replace("{}", key)


def test_postgres_stores_the_rows_apart_from_a_table_of_the_name(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A CTE hides a table of its name, and the window reads the joined one beside it."""

    test = "    where any(p.id == orders.id for p in prices_id)\n"
    source = asof_query(_ASOF, after=test).replace('"shop.prices"', '"__pietto_asof"')
    code, sql = _asof_sql(tmp_path, capsys, source, "postgres")
    assert code == 0, sql
    assert sql.count('WITH "__pietto_asof_rows" AS MATERIALIZED (') == 1
    assert sql.count('FROM "__pietto_asof_rows"') == 2
    assert sql.count('FROM "__pietto_asof" AS "price"') == 1


@pytest.mark.parametrize("dialect", DIALECTS)
@pytest.mark.parametrize(
    "join, select, order, first",
    [
        (_ASOF, "", "orders.id", True),
        (_ASOF + "\n    where orders.product_id == 7", "", "orders.id", True),
        (_ASOF + "\n    left join p2 on p2.id == orders.id", "", "orders.id", True),
        # These can fail, lose rows, order them by prices or make a value of several.
        (
            _ASOF.replace("left", "inner") + "\n    where orders.id + 1 > 0",
            "",
            "orders.id",
            False,
        ),
        (_ASOF + "\n    where price.amount_cents > 3", "", "orders.id", False),
        (_ASOF + "\n    inner join p2 on p2.id == orders.id", "", "orders.id", False),
        (_ASOF, "", "price.amount_cents, orders.id", False),
        (
            _ASOF + "\n    group by orders.id",
            "select order_id = orders.id, n = count()",
            "order_id",
            False,
        ),
        (_ASOF, "select n = count(), order_id = max(orders.id)", "", False),
        (
            _ASOF,
            "select:\n        n = row_number() window(order by orders.id)",
            "orders.id",
            False,
        ),
    ],
    ids=[
        "plain",
        "where",
        "left",
        "inner",
        "price",
        "inner later",
        "order",
        "group",
        "aggregate",
        "window",
    ],
)
def test_the_limit_of_an_asof_query_leaves_its_window_the_first_orders(
    join: str,
    select: str,
    order: str,
    first: bool,
    dialect: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """The window reads as many orders as the LIMIT, from a relation that the server computes
    once, where each of them has a row in the result."""

    let = "let price = prices" + ("\n    let p2 = prices_id" if "p2" in join else "")
    select = select or "select order_id = orders.id, c = price.amount_cents"
    source = asof_query(join, select=select, let=let, connector=dialect)
    source = source.replace("    id: Int\n", "    id: Int\n    o_key = unique(id)\n", 1)
    source += (f"    order by {order}\n" if order else "") + "    limit 20\n"
    code, sql = _asof_sql(tmp_path, capsys, source, dialect)
    assert code == 0 and sql.endswith("\nLIMIT 20"), sql
    assert sql.count("LIMIT 20") == (2 if first else 1)
    if not first:
        assert "__pietto_first" not in sql
        return
    head, _, rest = sql.partition("\n)\n")
    where = 'WHERE "orders"."product_id" = 7\n' if "where" in join else ""
    assert head == _for(
        dialect,
        'WITH "__pietto_first" AS (\nSELECT\n'
        '    "orders"."id" AS "__pietto_first_0",\n'
        '    "orders"."product_id" AS "__pietto_first_1",\n'
        '    "orders"."ordered_at" AS "__pietto_first_2"\n'
        f'FROM "shop"."orders" AS "orders"\n{where}'
        'ORDER BY\n    "orders"."id" ASC\nLIMIT 20',
    )
    # MySQL reads the relation twice as the relation of any other table with a LIMIT.
    read = '"__pietto_first"'
    if dialect == "mysql":
        read = f"(\nSELECT *\nFROM {read}\nLIMIT 18446744073709551615\n)"
    keys, time = '"__pietto_first"."__pietto_first_1"', '"__pietto_first_2"'
    rows = _latest_rows(
        dialect,
        "left",
        f'FROM {read} AS "__pietto_first"',
        '"shop"."prices" AS "price"',
        ((keys, '"price"."product_id"'),),
        (f'"__pietto_first".{time}', '"price"."valid_from"'),
        fields=(
            '"__pietto_first"."__pietto_first_0"',
            keys,
            f'"__pietto_first".{time}',
        ),
        once="left join p2" in join,
        tested=f"{keys} = 7" if where and dialect == "postgres" else "",
    )
    assert rows in rest


@pytest.mark.parametrize("dialect", DIALECTS)
@pytest.mark.parametrize("swapped", [False, True])
def test_an_inner_asof_page_counts_only_orders_with_a_price(
    dialect: str,
    swapped: bool,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Taking orders before checking the earliest price would lose later matches."""
    join = _ASOF.replace("left", "inner")
    if swapped:
        join = join.replace(KEY, "price.product_id == orders.product_id").replace(
            TIME, "price.valid_from <= orders.ordered_at"
        )
    source = asof_query(join, after="    where orders.id > 1\n", connector=dialect)
    source = source.replace("    id: Int\n", "    id: Int\n    o_key = unique(id)\n", 1)
    source += "    order by orders.id desc\n    limit 20\n"
    code, sql = _asof_sql(tmp_path, capsys, source, dialect)
    assert code == 0, sql
    assert sql.endswith(" DESC\nLIMIT 20")
    lower, after = sql.split("\nLIMIT 20", 1)
    assert "MIN(" in lower and "EXISTS (" in lower
    assert lower.count(" > 1") == 2
    assert _asof_rows(sql) == sorted([(2, 10), (2, None), (3, 1)], key=repr)
    assert _for(dialect, 'INNER JOIN "__pietto_eligible"') in lower
    assert "MAX(" in after and " OVER (" in after
    assert _for(dialect, '"latest_t"') in after
    assert sql.count(_for(dialect, '"shop"."prices"')) == (
        1 if dialect == "postgres" else 3
    )


@pytest.mark.parametrize("dialect", DIALECTS)
@pytest.mark.parametrize(
    "where, order, page",
    [
        ("where price.amount_cents > 3", "orders.id", 20),
        ("", "price.amount_cents, orders.id", 20),
        ("", "orders.id", 15_000),
    ],
)
def test_an_inner_asof_page_keeps_a_late_test_or_order(
    dialect: str,
    where: str,
    order: str,
    page: int,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    join = _ASOF.replace("left", "inner")
    source = asof_query(
        join, after=f"    {where}\n" if where else "", connector=dialect
    )
    source = source.replace("    id: Int\n", "    id: Int\n    o_key = unique(id)\n", 1)
    source += f"    order by {order}\n    limit {page}\n"
    code, sql = _asof_sql(tmp_path, capsys, source, dialect)
    assert code == 0, sql
    assert "__pietto_first" not in sql
    assert "__pietto_eligible" not in sql


@pytest.mark.parametrize("dialect", DIALECTS)
@pytest.mark.parametrize("name", ["__pietto_first", "other"])
def test_the_first_rows_of_an_asof_query_have_a_name_of_their_own(
    name: str, dialect: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The relation that holds them took the name of a source, whose table stood in its place, or
    that of a table, which PostgreSQL emission then refused to read."""

    table = "__pietto_first" if name == "other" else "theirs"
    source = asof_query(
        _ASOF,
        select="left join i on i.id == orders.id\n    select order_id = orders.id",
        let=f"let price = prices\n    let i = {name}",
        connector=dialect,
    )
    source = source.replace("    id: Int\n", "    id: Int\n    o_key = unique(id)\n", 1)
    source = source.replace(
        "\nquery q:",
        f"\nshape Other:\n    id: Int\n    i_key = unique(id)\n\n"
        f'source {name}: Other = {dialect}.table("{table}")\n\nquery q:',
    )
    source += "    order by orders.id\n    limit 20\n"
    code, sql = _asof_sql(tmp_path, capsys, source, dialect)
    assert code == 0, sql
    assert sql.startswith(_for(dialect, 'WITH "__pietto_first2" AS (\n')), sql
    assert sql.count(_for(dialect, f'JOIN "{table}" AS "i"')) == 1
    assert _for(dialect, '"__pietto_first" AS "__pietto_first"') not in sql


@pytest.mark.parametrize("dialect", DIALECTS)
def test_the_limit_of_an_asof_query_admits_no_asof_join_beside_a_full_join(
    dialect: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """MySQL refuses the two in one relation, and a relation of the first rows does not part them."""

    join = f"full join p2 on orders.id == p2.id\n    {_ASOF}"
    let = "let price = prices\n    let p2 = prices_id"
    source = asof_query(join, let=let, connector=dialect)
    source = source.replace("    id: Int\n", "    id: Int\n    o_key = unique(id)\n")
    source += "    order by orders.id, p2.id\n    limit 20\n"
    code, output = _asof_sql(tmp_path, capsys, source, dialect)
    assert "__pietto_first" not in output
    refusal = "MySQL has no ASOF JOIN in a relation with a FULL JOIN yet"
    assert (code, refusal in output) == (
        (1, True) if dialect == "mysql" else (0, False)
    )


# How often one SELECT each reads the prices: in the window and in the JOIN, or in the JOIN alone.
@pytest.mark.parametrize(
    "name, reads", [("asof", 2), ("reach", 2), ("first", 2), ("later", 1)]
)
def test_the_names_that_an_asof_join_makes_give_way_to_those_of_the_file(
    name: str, reads: int, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    name = f"__pietto_{name}"
    source = asof_query(
        _ASOF.replace("price", name),
        let=f"let {name} = prices",
        select=f"select order_id = orders.id, c = {name}.amount_cents",
        connector="mysql",
    )
    if reads == 1:
        source = _with_key_types(source, "Any", "Int")
    first = source.replace("    id: Int\n", "    id: Int\n    o_key = unique(id)\n", 1)
    for text in (source, first + _BY_ID):
        code, sql = _asof_sql(tmp_path, capsys, text, "mysql")
        assert code == 0 and _asof_rows(sql) == _TIED, sql
        # No table of the SQL's own has the name: MySQL refuses two of one in a SELECT.
        assert sql.count(f" AS `{name}`") == reads


@pytest.mark.parametrize(
    "kind, order, rows",
    [
        ("left", "orders.id", [(1, 10), (1, None)]),
        ("left", "orders.id desc", [(5, None), (6, None)]),
        # The orders 4 to 6 have no price.
        ("inner", "orders.id desc", [(2, 10), (2, None), (3, 1)]),
    ],
)
def test_the_limit_of_an_asof_query_counts_the_rows_of_its_result(
    kind: str,
    order: str,
    rows: list[tuple[int, int | None]],
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    source = asof_query(_ASOF.replace("left", kind), connector="mysql")
    source = source.replace("    id: Int\n", "    id: Int\n    o_key = unique(id)\n", 1)
    tail = f"    order by {order}\n    limit {len(rows)}\n"
    code, sql = _asof_sql(tmp_path, capsys, source + tail, "mysql")
    assert code == 0 and _asof_rows(sql) == sorted(rows, key=repr), sql


def _golden_artifacts(dialect: str) -> dict[str, str]:
    """Each query of the golden input and its artifact of the golden SQL."""

    source_path, sql_path = GOLDENS[dialect]
    source = (REPO_ROOT / source_path).read_text(encoding="utf-8")
    names = [
        line.removeprefix("query ").removesuffix(":")
        for line in source.splitlines()
        if line.startswith("query ")
    ]
    golden = (REPO_ROOT / sql_path).read_text(encoding="utf-8")
    # emit-sql text: a `-- <name>` line, then the SQL ending with `;`.
    statements = golden.removesuffix(";\n").split(";\n\n")
    return {
        name: statement.removeprefix(f"-- {name}\n")
        for name, statement in zip(names, statements, strict=True)
    }


GOLDENS = {
    "postgres": (GOLDEN_INPUT, GOLDEN_SQL),
    "mysql": (MYSQL_GOLDEN_INPUT, MYSQL_GOLDEN_SQL),
}
GOLDEN_ARTIFACTS = {dialect: _golden_artifacts(dialect) for dialect in DIALECTS}
# The golden's queries with a JOIN block; every other query but
# named_customers ends in a tail `where [not] any(...)` existence filter.
GOLDEN_JOINS = frozenset(
    {
        "order_names",
        "customer_regions",
        "orders_or_customers",
        "order_customer_pairs",
        "order_region_pairs",
        "big_order_names",
        "orders_with_named_customers",
        "recent_order_regions",
        "regions_and_ordering_customers",
        "customer_peers",
        "order_stats",
        "orders_of_named_customers",
    }
)


# The golden's last-position existence filters, once a SEMI and an ANTI JOIN:
# a tail `where [not] any(...)` reads its relation under its own value alias.
GOLDEN_TAIL_ANY = {
    "customers_with_orders": HAS_ORDERS.replace('"o"', '"_pietto_value_1"'),
    "customers_without_big_orders": HAS_NO_BIG_ORDERS.replace(
        '"o"', '"_pietto_value_2"'
    ),
}


@pytest.mark.parametrize("dialect", DIALECTS)
@pytest.mark.parametrize(
    "name",
    [
        name
        for name in GOLDEN_ARTIFACTS["postgres"]
        if name not in GOLDEN_JOINS and name != "named_customers"
    ],
)
def test_each_golden_tail_any_renders_its_reviewed_exists_filter(
    name: str, dialect: str
) -> None:
    lines = GOLDEN_ARTIFACTS[dialect][name].split("\n")
    start = next(index for index, line in enumerate(lines) if line.startswith("FROM "))

    assert lines[start:] == [
        _for(dialect, CUSTOMERS_FROM),
        _for(dialect, f"WHERE {GOLDEN_TAIL_ANY[name]}"),
    ]


@pytest.mark.parametrize("dialect", DIALECTS)
def test_complete_join_sql_matches_golden(
    dialect: str, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    source_path, sql_path = GOLDENS[dialect]
    monkeypatch.chdir(REPO_ROOT)

    assert cli.main(["emit-sql", str(source_path), "--dialect", dialect]) == 0
    emitted = capsys.readouterr()
    assert emitted.err == ""
    assert emitted.out.encode() == (REPO_ROOT / sql_path).read_bytes()


@pytest.mark.parametrize("mode", ["loose", "checked", "strict"])
def test_cli_join_golden_checks_and_emits_in_every_mode(
    mode: str, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.chdir(REPO_ROOT)
    assert cli.main(["check", GOLDEN_INPUT, "--check-mode", mode]) == 0
    checked = capsys.readouterr()
    assert checked.err == ""
    assert (
        cli.main(
            ["emit-sql", GOLDEN_INPUT, "--dialect", "postgres", "--check-mode", mode]
        )
        == 0
    )
    emitted = capsys.readouterr()
    assert emitted.err == ""
    assert emitted.out.encode() == (REPO_ROOT / GOLDEN_SQL).read_bytes()


def test_readme_quick_start_emits_the_guide_sql_and_detects_join_mistakes(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Run the quick start, then try the two mistakes from the examples guide."""
    readme = (REPO_ROOT / "README.md").read_text(encoding="utf-8")
    section = readme.split("## Quick start", 1)[1].split("\n## ", 1)[0]
    blocks = re.findall(r"```(\w+)\n(.*?)```", section, re.S)
    assert [language for language, _ in blocks] == ["pietto", "bash"]
    source, commands = (body for _, body in blocks)
    guide = (REPO_ROOT / "examples/README.md").read_text(encoding="utf-8")
    joins = guide.split("## Which customers should stay?", 1)[1].split("\n## ", 1)[0]
    (sql,) = re.findall(r"```sql\n(.*?)```", joins, re.S)
    (tmp_path / "shop.pietto").write_text(source, encoding="utf-8")
    monkeypatch.chdir(tmp_path)
    check, emit = (shlex.split(line) for line in commands.splitlines())
    assert check[:2] == ["pietto", "check"] and emit[:2] == ["pietto", "emit-sql"]
    assert cli.main([*check[1:], "--check-mode", "strict", "--format", "json"]) == 0
    assert json.loads(capsys.readouterr().out)["diagnostics"] == []
    assert cli.main(check[1:]) == 0
    assert capsys.readouterr() == ("OK: shop.pietto\n", "")
    assert cli.main(emit[1:]) == 0
    assert capsys.readouterr() == (sql, "")

    # Another target takes its own connector, and SQLite a table without a schema.
    for edited, dialect, refused in [
        (source, "mysql", "PIE-B1000"),
        (source.replace("postgres.table", "mysql.table"), "mysql", ""),
        (source.replace("postgres.table", "sqlite.table"), "sqlite", "PIE-S2306"),
        (source.replace('postgres.table("shop.', 'sqlite.table("'), "sqlite", ""),
    ]:
        Path("shop.pietto").write_text(edited, encoding="utf-8")
        assert cli.main([*emit[1:-1], dialect]) == bool(refused)
        out, err = capsys.readouterr()
        assert out.startswith("-- customer_totals\n") != bool(refused)
        assert refused in err
    # DuckDB runs projects alone.
    assert cli.main([*emit[1:-1], "duckdb"]) == 2
    assert "invalid choice: 'duckdb'" in capsys.readouterr().err

    for edited, code, severity, status in [
        (
            source.replace("    group by", "    where orders.amount > 0\n    group by"),
            "PIE-S2383",
            "warning",
            0,
        ),
        (
            source.replace(
                "    customer_key", "    credit: Int\n    customer_key"
            ).replace("sum(orders.amount)", "sum(customers.credit)"),
            "PIE-S2381",
            "error",
            1,
        ),
    ]:
        Path("shop.pietto").write_text(edited, encoding="utf-8")
        assert cli.main([*check[1:], "--format", "json"]) == status
        diagnostics = json.loads(capsys.readouterr().out)["diagnostics"]
        assert [(d["code"], d["severity"]) for d in diagnostics] == [(code, severity)]


def _nullable_join(
    dialect: str, kind: str, on: str, path: Path, capsys: pytest.CaptureFixture[str]
) -> str:
    fields = "Int Float Text Bool Date Timestamp UUID Bytes Json".split()
    path.write_text(
        "shape Row:\n    id: Int\n"
        + "".join(f"    f{i}: {name} | None\n" for i, name in enumerate(fields))
        + f'source t: Row = {dialect}.table("t")\nsource u: Row = {dialect}.table("u")\n'
        + f"query q:\n    from t\n    let r = u\n    {kind} join r on {on}\n"
        + "    select:\n        a = t.id\n        b = r.id\n",
        encoding="utf-8",
    )
    assert cli.main(["emit-sql", str(path), "--dialect", dialect]) == 0
    return capsys.readouterr().out.removesuffix(";\n")


@pytest.mark.parametrize("kind", ["inner", "left", "right"])
@pytest.mark.parametrize(
    ("field", "constant"),
    [
        ("f0", "0"),
        ("f1", "0"),
        ("f2", "''"),
        ("f3", "FALSE"),
        ("f4", "DATE '1970-01-01'"),
        ("f5", "DATE '1970-01-01'"),
        ("f6", "'00000000-0000-0000-0000-000000000000'"),
        ("f7", "''"),
        ("f8", "'null'"),
    ],
)
def test_postgresql_joins_two_null_keys_by_an_equality(
    kind: str,
    field: str,
    constant: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """PostgreSQL can hash and merge on `=` alone, never on IS NOT DISTINCT FROM."""
    on = f"same_value(t.{field}, r.{field})"
    sql = _nullable_join("postgres", kind, on, tmp_path / "q.pietto", capsys)
    assert (
        f' ON (("t"."{field}" IS NULL) = ("r"."{field}" IS NULL)) AND '
        f'(COALESCE("t"."{field}", {constant}) = COALESCE("r"."{field}", {constant}))'
    ) in sql


def test_postgresql_joins_two_null_durations_by_an_equality(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    on = "same_value(t.f5 - t.f5, r.f5 - r.f5)"
    sql = _nullable_join("postgres", "left", on, tmp_path / "q.pietto", capsys)
    assert ", 0) = COALESCE(" in sql and " IS NOT DISTINCT FROM " not in sql


@pytest.mark.parametrize(
    "on",
    [
        "same_value(t.f0, r.f0) or t.id == r.id",
        "not same_value(t.f0, r.f0)",
        "same_value(t.f0, 1) and t.id == r.id",
        "same_value(t.f0, t.id) and t.id == r.id",
    ],
)
def test_postgresql_keeps_the_native_test_where_it_is_no_join_key(
    on: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    sql = _nullable_join("postgres", "left", on, tmp_path / "q.pietto", capsys)
    assert " IS NOT DISTINCT FROM " in sql
    assert "COALESCE" not in sql


@pytest.mark.parametrize("kind", ["inner", "left", "right", "full"])
@pytest.mark.parametrize(
    "test", ["t.f0 == r.f0", "not r.f0 != t.f0", "(r.f0 == t.f0 or t.id == 1)"]
)
def test_mysql_keeps_an_equality_beside_a_null_safe_test_of_its_columns(
    kind: str, test: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """MySQL 8.4 drops `a = b` where an index lookup by `a <=> b` serves a table, and then
    keeps two NULLs: no lookup by a column itself is left to it."""
    path = tmp_path / "q.pietto"
    same = "same_value(t.f0, r.f0)"
    if kind == "full":
        test = "t.f0 == r.f0"
    sql = _nullable_join("mysql", kind, f"{same} and {test}", path, capsys)
    assert (
        "((COALESCE(`t`.`f0`, `t`.`f0`) <=> `r`.`f0`) AND "
        "(`t`.`f0` <=> COALESCE(`r`.`f0`, `r`.`f0`)))"
    ) in sql
    exists = f"any(same_value(z.f0, t.f0) and ({test.replace('r.', 'z.')}) for z in u)"
    if kind != "full":
        sql = _nullable_join("mysql", kind, exists, path, capsys)
        assert "`f0`) <=> `t`.`f0`) AND " in sql
        assert "`f0` <=> `t`.`f0`" not in sql
    # Columns of another type, and columns that are never NULL, are no such equality.
    other = f"{same} and t.f2 == r.f2 and t.id == r.id"
    if kind != "full":
        assert "(`t`.`f0` <=> `r`.`f0`)" in _nullable_join(
            "mysql", kind, other, path, capsys
        )


def test_a_full_join_matches_two_null_keys_on_each_dialect(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = tmp_path / "q.pietto"
    same = "same_value(r.f0, t.f0)"
    assert _nullable_join("postgres", "full", same, path, capsys).endswith(
        'FULL JOIN "u" AS "r" ON (("r"."f0" IS NULL) = ("t"."f0" IS NULL)) AND '
        '(COALESCE("r"."f0", 0) = COALESCE("t"."f0", 0))'
    )
    assert _nullable_join("sqlite", "full", same, path, capsys).endswith(
        "FULL JOIN `u` AS `r` ON `r`.`f0` IS NOT DISTINCT FROM `t`.`f0`"
    )
    # Beside a JOIN SQLite compares two Bytes fields so too.
    bytes_test = "same_value(t.f7, r.f7) and t.id == r.id"
    assert _nullable_join("sqlite", "left", bytes_test, path, capsys).endswith(
        "LEFT JOIN `u` AS `r` ON (`t`.`f7` IS NOT DISTINCT FROM `r`.`f7`)"
        " AND (`t`.`id` = `r`.`id`)"
    )
    # A matched row can have only NULL keys: the value beside `t` tells the unmatched ones.
    assert _nullable_join("mysql", "full", same, path, capsys).endswith(
        "FROM `t` AS `t`\nCROSS JOIN (SELECT 1 AS `m`) AS `__pietto_left`\n"
        "RIGHT JOIN `u` AS `r` ON (`r`.`f0` <=> `t`.`f0`)\n"
        "WHERE `__pietto_left`.`m` IS NULL\n) AS `__pietto_full`"
    )
    # Beside an equality its left key does, as in a FULL JOIN on equalities alone.
    both = f"{same} and t.id == r.id"
    assert _nullable_join("mysql", "full", both, path, capsys).endswith(
        "FROM `t` AS `t`\n"
        "RIGHT JOIN `u` AS `r` ON (`r`.`f0` <=> `t`.`f0`) AND (`t`.`id` = `r`.`id`)\n"
        "WHERE `t`.`id` IS NULL\n) AS `__pietto_full`"
    )


@pytest.mark.parametrize("output_format", ["text", "json"])
@pytest.mark.parametrize(
    ("dialect", "joins", "reason", "warning"),
    [
        (
            dialect,
            "    let p = peers\n    full join p on rows.name == p.name\n",
            _for(dialect, FULL_REFUSAL.format("p")),
            ("13:20", "this FULL JOIN equality is not between canonical Int fields"),
        )
        for dialect in DIALECTS
    ]
    + [
        (
            dialect,
            "    where any(rows.id == s.id for s in peers)\n"
            "    let p = peers\n    full join p on rows.id == p.id\n",
            _for(dialect, PENDING_FULL_REFUSAL.format("p")),
            (
                "14:5",
                "a `where any(...)` or `where not any(...)` filter comes before "
                "this FULL JOIN",
            ),
        )
        for dialect in DIALECTS
    ],
    ids=["text-full", "mysql-text-full", "semi-full", "mysql-semi-full"],
)
def test_cli_refuses_one_join_relation_and_keeps_other_artifacts(
    output_format: str,
    dialect: str,
    joins: str,
    reason: str,
    warning: tuple[str, str] | None,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    source = (
        "shape Row:\n    id: Int\n    name: Text\n"
        f'source rows: Row = {dialect}.table("shop.rows")\n'
        f'source peers: Row = {dialect}.table("shop.peers")\n'
        "query okay:\n    from rows\n    select:\n        id\n"
        "query refused:\n    from rows\n" + joins + "    select:\n        rows.id\n"
    )
    path = tmp_path / "refusal.pietto"
    path.write_text(source)
    assert (
        cli.main(
            ["emit-sql", str(path), "--dialect", dialect, "--format", output_format]
        )
        == 1
    )
    captured = capsys.readouterr()
    quote = "`" if dialect == "mysql" else '"'
    select = f"SELECT {MYSQL_HINT}" if dialect == "mysql" else "SELECT"
    expected_sql = (
        f"{select}\n    {quote}id{quote} AS {quote}id{quote}\n"
        f"FROM {quote}shop{quote}.{quote}rows{quote}"
    )
    backend = "MySQL" if dialect == "mysql" else "PostgreSQL"
    message = (
        f"{backend} SQL emission is not implemented for RelationIR: refused. {reason}"
    )
    warning_message = (
        None
        if warning is None
        else (
            f"Single-file SQL emission is unavailable because {warning[1]}; this "
            "warning does not change check's exit status, but emit-sql will "
            "refuse this relation."
        )
    )
    if output_format == "text":
        assert captured.out == f"-- okay\n{expected_sql};\n"
        assert captured.err == (
            (
                f"{path}:{warning[0]} PIE-S2385 warning: {warning_message}\n"
                if warning is not None
                else ""
            )
            + f"{path}:10:1 PIE-B1000 error: {message}\n"
        )
    else:
        assert captured.err == ""
        payload = json.loads(captured.out)
        assert payload["ok"] is False
        assert payload["cli_errors"] == []
        assert payload["artifacts"] == [
            {"kind": "relation", "name": "okay", "sql": expected_sql}
        ]
        diagnostics = payload["diagnostics"]
        assert len(diagnostics) == 1 + (warning is not None)
        if warning is not None:
            reported = diagnostics.pop(0)
            assert (reported["code"], reported["severity"]) == (
                "PIE-S2385",
                "warning",
            )
            assert reported["message"] == warning_message
            assert reported["location"]["path"] == str(path)
            assert (
                f"{reported['location']['line']}:{reported['location']['column']}"
                == warning[0]
            )
        diagnostic = diagnostics[0]
        assert diagnostic["code"] == "PIE-B1000"
        assert diagnostic["severity"] == "error"
        assert diagnostic["message"] == message
        assert diagnostic["location"]["path"] == str(path)
        assert diagnostic["location"]["line"] == 10
        assert diagnostic["location"]["column"] == 1


@pytest.mark.parametrize("command", ["check", "emit-sql"])
def test_join_golden_is_deterministic_across_hash_seeds(command: str) -> None:
    arguments = [
        sys.executable,
        "-P",
        "-c",
        "from pietto.cli import main; raise SystemExit(main())",
        command,
        GOLDEN_INPUT,
    ]
    if command == "emit-sql":
        arguments.extend(["--dialect", "postgres"])
    outputs = []
    for seed in ("0", "1"):
        # The child runs the install (R-L5-10); -I would drop PYTHONHASHSEED too.
        environment = {**os.environ, "PYTHONHASHSEED": seed}
        environment.pop("PYTHONPATH", None)
        completed = subprocess.run(
            arguments, cwd=REPO_ROOT, env=environment, capture_output=True, check=False
        )
        assert completed.returncode == 0, completed.stderr
        outputs.append((completed.stdout, completed.stderr))
    assert outputs[0] == outputs[1]


_ASOF_FULL = "let p2 = prices_id\n    full join p2 on orders.id == p2.id"


# PAIRS.md 5.3 P-S25-2 to 8 of the Phase77 qualification pack, in the order of
# mysql_paired.FORMS: each query's `asof_query` parts and the pack's MySQL SQL,
# its fragment counts (kind, asof JOINs, UNION ALLs of the FULL JOINs, p2 and p3
# right-only branches, the earlier key and time).
_S25_LEFT = f"asof left join price on {KEY} and {TIME}"
_S25_INNER = f"asof inner join price on {KEY} and {TIME}"
_S25_BEFORE = f"{_ASOF_FULL}\n    let price = prices"
_S25_AFTER = f"    {_ASOF_FULL}\n"
_S25_P3 = "    let p3 = prices_id\n    full join p3 on orders.id == p3.id\n"
_S25_ORDERS = ("`orders`.`product_id`", "`orders`.`ordered_at`")
_S25_PORT_12 = (
    "`__pietto_full`.`__pietto_full_1`",
    "`__pietto_full`.`__pietto_full_2`",
)
_S25_PORT_23 = (
    "`__pietto_full`.`__pietto_full_2`",
    "`__pietto_full`.`__pietto_full_3`",
)
_S25_FORMS: dict[
    str, tuple[dict[str, str], tuple[str, int, int, int, int, tuple[str, str]]]
] = {
    "full_before": (
        {"join": _S25_LEFT, "let": _S25_BEFORE},
        ("LEFT", 1, 1, 1, 0, _S25_PORT_12),
    ),
    "full_before_inner": (
        {"join": _S25_INNER, "let": _S25_BEFORE},
        ("INNER", 1, 1, 1, 0, _S25_PORT_12),
    ),
    "full_after": (
        {"join": _S25_LEFT, "after": _S25_AFTER},
        ("LEFT", 2, 1, 1, 0, _S25_ORDERS),
    ),
    "full_after_inner": (
        {"join": _S25_INNER, "after": _S25_AFTER},
        ("INNER", 2, 1, 1, 0, _S25_ORDERS),
    ),
    "between_fulls": (
        {"join": _S25_LEFT, "let": _S25_BEFORE, "after": _S25_P3},
        ("LEFT", 2, 3, 2, 1, _S25_PORT_12),
    ),
    "full_inner_ids": (
        {
            "join": _S25_INNER,
            "let": _S25_BEFORE,
            "select": "select order_id = orders.id, full_id = p2.id, "
            "c = price.amount_cents",
        },
        ("INNER", 1, 1, 1, 0, _S25_PORT_23),
    ),
    "two_fulls_inner": (
        {
            "join": _S25_INNER,
            "let": _S25_BEFORE,
            "after": _S25_P3,
            "select": "select order_id = orders.id, first_full_id = p2.id, "
            "second_full_id = p3.id, c = price.amount_cents",
        },
        ("INNER", 2, 3, 2, 1, _S25_PORT_23),
    ),
}
# Every name of the seven files, the `mysql.table` locator parts included.
_S25_NAMES = (
    "Order Price PriceOn Price3 PriceId PriceTwo PriceNone Rate PriceKeyed id"
    " product_id region ordered_at ordered_on week_start score amount valid_from"
    " valid_to valid_on amount_cents price_key on_key p3_key id_key a_key b_key"
    " rate_key order_price o p orders prices prices_on prices3 prices_id"
    " prices_two prices_none rates prices_keyed shop price_table q price p2 p3"
    " order_id c full_id first_full_id second_full_id"
).split()
_S25_FOLDS = list(dict.fromkeys(name.lower() for name in _S25_NAMES))
# Price and price stay equal ignoring case, as in the forms.
_S25_RENAMES = {
    "short": {
        name: ("N" if name[0].isupper() else "n") + str(_S25_FOLDS.index(name.lower()))
        for name in _S25_NAMES
    },
    "63_bytes": {name: name + "_" * (63 - len(name)) for name in _S25_NAMES},
}


def _s25_form(name: str) -> str:
    return asof_query(connector="mysql", **_S25_FORMS[name][0])


def _s25_emit(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], source: str, *options: str
) -> tuple[int, str]:
    path = tmp_path / "shop.pietto"
    # Preserve the line endings of each example on all hosts.
    path.write_text(source, encoding="utf-8", newline="\n")
    code = cli.main(["emit-sql", str(path), "--dialect", "mysql", *options])
    return code, capsys.readouterr().out


@pytest.mark.parametrize("rename", ["none", *_S25_RENAMES])
@pytest.mark.parametrize("name", list(_S25_FORMS))
def test_mysql_emits_an_asof_join_beside_a_full_join_in_a_paired_file(
    name: str, rename: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The pack's SQL with only the file's names changed; empty lines and the
    final newline do not count."""

    source, expected = _s25_form(name), _S25_FORMS[name][1]
    names = _S25_RENAMES.get(rename, {})
    if rename == "short":
        source = source.replace("\n\n", "\n\n\n")
    elif rename != "none":
        source = "\n".join(line for line in source.split("\n") if line)
    source = re.sub(
        r"[A-Za-z_]\w*", lambda match: names.get(match[0], match[0]), source
    )
    code, output = _s25_emit(tmp_path, capsys, source, "--format", "json")
    document = json.loads(output)
    assert (code, document["diagnostics"]) == (0, [])
    assert [item["name"] for item in document["artifacts"]] == [
        names.get(label, label) for label in ("price_table", "q")
    ]
    back = {new: old for old, new in names.items()}
    sql = re.sub(
        r"`([^`]*)`",
        lambda match: f"`{back.get(match[1], match[1])}`",
        document["artifacts"][1]["sql"],
    )
    kind, asof, unions, p2, p3, (key, time) = expected
    joined = "`shop`.`prices` AS `price`"
    # What each asof JOIN reads: the orders, or the FULL JOIN before it.
    earlier = sql.split(" AS `side`\n")[1].split("\nUNION ALL\nSELECT NULL")[0]
    first = "`orders`.`id`"
    fields = None
    if "full" in key:
        fields = tuple(f"{time[:-2]}{at}`" for at in range(int(time[-2]) + 1))
        first = fields[0]
    rows = _latest_rows(
        "mysql",
        kind,
        earlier,
        joined,
        ((key, "`price`.`product_id`"),),
        (time, "`price`.`valid_from`"),
        fields=fields,
    )
    assert sql.count(rows) == asof
    sql = sql.replace(rows, earlier).replace("`__pietto_asof`.`__pietto_asof_0`", first)
    counts = {
        "UNION ALL": unions,
        "RIGHT JOIN `shop`.`prices_id` AS `p2` ON `orders`.`id` = `p2`.`id`\n"
        "WHERE `orders`.`id` IS NULL\n) AS `__pietto_full`": p2,
        "RIGHT JOIN `shop`.`prices_id` AS `p3` ON "
        "`__pietto_full`.`__pietto_full_0` = `p3`.`id`\n"
        "WHERE `__pietto_full`.`__pietto_full_0` IS NULL\n) AS `__pietto_full`": p3,
    }
    assert {fragment: sql.count(fragment) for fragment in counts} == counts


@pytest.mark.parametrize(
    ("clauses", "read"),
    [
        ("    inner join days on {}\n", ""),
        ("    left join days on {}\n", ""),
        ("    right join days on {}\n", ""),
        ("    inner join days on same(days, stamps)\n", ""),
        ("    where any({} for days in days)\n", "_pietto_value_1"),
        ("    where not any({} for days in days)\n", "_pietto_value_1"),
    ],
    ids=["inner", "left", "right", "relationship", "any", "not any"],
)
def test_mysql_tests_a_day_beside_a_timestamp_twice_in_each_join(
    clauses: str, read: str, tmp_path: Path
) -> None:
    """The first test reads an index of `day`, which finds the next day for a Timestamp half a
    second before midnight; MySQL cannot drop the second one."""
    run = cli_public.emit_sql(
        tmp_path,
        "shape Day:\n    day: Date\n    since: Timestamp\n    key = unique(day, since)\n"
        "shape Stamp:\n    id: Int\n    at: Timestamp\n"
        "relationship same(d: Day, s: Stamp): d.day == s.at\n"
        'source days: Day = mysql.table("days")\n'
        'source stamps: Stamp = mysql.table("stamps")\n'
        "query result:\n    from stamps\n"
        + clauses.format("days.day == stamps.at")
        + "    select:\n        id = stamps.id\n",
        "mysql",
        "--format",
        "json",
    )
    assert run.code == 0, run.out
    day = f"`{read or 'days'}`.`day`"
    twice = f"{day} = `stamps`.`at` AND CAST({day} AS DATETIME(6)) = `stamps`.`at`"
    sql = run.json["artifacts"][-1]["sql"]
    assert sql.count(twice) == sql.count("CAST(") == sql.count(f"{day} = ") == 1, sql


@pytest.mark.parametrize("name", list(_S25_FORMS))
def test_mysql_join_layout_preserves_both_statements(
    name: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = _s25_form(name)
    expected = _s25_emit(tmp_path, capsys, source)
    assert expected[0] == 0
    layout = "# review\r\n  \r\n" + source.replace("select ", "select  ").replace(
        "\n", "  \r\n"
    )
    assert _s25_emit(tmp_path, capsys, layout) == expected


def test_mysql_text_output_emits_a_paired_s25_file(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    code, output = _s25_emit(tmp_path, capsys, _s25_form("between_fulls"))
    assert code == 0
    assert "LATERAL" not in output and output.count(" OVER (") == 2
    # One of the last FULL JOIN, one of each window and one of each window's two reads of the
    # first FULL JOIN.
    assert output.count("UNION ALL") == 1 + 2 * (1 + 2)


def _asof_keys(
    tmp_path: Path, dialect: str, *types: str, source: str = CANONICAL
) -> str:
    """The SQL of the asof JOIN whose earlier and joined key have these types."""

    postgres = dialect == "postgres"
    source = source.replace("postgres.table", f"{dialect}.table")
    contract = json.loads(project_contract(dialect))
    keys = [
        field["representation"]
        for item in contract["sources"]
        for field in item["fields"]
        if field["name"] == "product_id"
    ]
    for key, name in zip(keys, types, strict=True):
        tag, _, size = name.removesuffix(")").partition("(")
        numbers = [int(number) for number in size.split(",") if number]
        source = source.replace(
            "    product_id: Int\n",
            f"    product_key: {'Text' if tag.endswith('char') else name}\n",
            1,
        )
        if tag == "Timestamp":
            key["storage"] = {"kind": "pg_timestamp" if postgres else "my_datetime"}
            key["storage"]["fractional_seconds"] = 6
            key["domain"] = {"kind": "timestamp"}
        elif tag == "Date":
            key["storage"] = {"kind": "pg_date" if postgres else "my_date"}
            key["domain"] = {"kind": "date"}
        elif tag == "Decimal":
            digits = dict(zip(("precision", "scale"), numbers, strict=True))
            kind = "pg_numeric" if postgres else "my_decimal"
            key["storage"] = {"kind": kind, **digits}
            key["domain"] = {"kind": "decimal", **digits}
        elif tag.endswith("char"):
            key["storage"] = {
                "kind": f"{'pg' if postgres else 'my'}_{tag}",
                "length": numbers[0],
            }
            key["domain"] = {
                "kind": "text",
                "max_characters": numbers[0],
                "encoding": "UTF8" if postgres else "utf8mb4",
                "collation": "C" if postgres else "utf8mb4_0900_bin",
                "padding": "NO PAD",
            }
    source = source.replace("product_key", "product_id")
    root = cli_public.project(
        tmp_path, {"main.pietto": source, "contract.json": json.dumps(contract)}
    )
    project = cli_public.run(
        *("emit-sql", "--project", root, "--module", "main.pietto"),
        *("--kind", "query", "--name", "order_prices", "--dialect", dialect),
        *("--emission-contract", "contract.json", "--format", "json"),
    )
    assert project.code == 0, project.out
    return project.json["sql"]


@pytest.mark.parametrize("dialect", DIALECTS)
@pytest.mark.parametrize(
    "types",
    [
        ("Timestamp", "Date"),
        ("Int", "Decimal(12,2)"),
        ("Decimal(12,2)", "Int"),
        ("Decimal(12,2)", "Decimal(11,0)"),
        ("Decimal(12,2)", "Decimal(12,2)"),
    ],
    ids=",".join,
)
def test_a_mysql_asof_join_on_keys_of_two_types_keeps_the_latest_row_test(
    tmp_path: Path, dialect: str, types: tuple[str, str]
) -> None:
    """The window compares its keys as they are. MySQL would look an index on one up by a value of
    the other that it rounds, as a Timestamp to a day; the test casts what it must."""

    sql = _asof_keys(tmp_path, dialect, *types)
    if dialect == "postgres" or types[0] == types[1]:
        assert " OVER (" in sql and "EXISTS" not in sql
        return
    assert " OVER (" not in sql and sql.count("NOT (EXISTS (") == 1
    if types[0] == "Timestamp":
        assert sql.count(" = CAST(`") == 2 and sql.count(" AS DATETIME(6))") == 2


@pytest.mark.parametrize("dialect", DIALECTS)
@pytest.mark.parametrize("handed", ["chosen", "other"])
@pytest.mark.parametrize("first", ["orders", "prices"])
def test_a_chain_with_an_asof_join_on_keys_of_two_types_has_a_statement(
    tmp_path: Path, dialect: str, first: str, handed: str
) -> None:
    """MySQL keeps the latest-row test in the one JOIN, which reads its earlier relation once, and
    the window in the other, whose bound reads a step before it again."""

    second = "prices" if first == "orders" else "orders"
    time = {"orders": "ordered_at", "prices": "valid_from"}
    step = (
        "    let other = {}\n    asof left join other on {}.product_id == other.product_id"
        " and {}.ordered_at >= other.{}\n"
    )
    source = CANONICAL[: CANONICAL.index("query order_prices")].replace(
        "    ordered_at: Timestamp\n",
        "    ordered_at: Timestamp\n    id_key = unique(id)\n"
        "    order_key = unique(product_id, ordered_at)\n",
    )
    source += (
        "table chosen:\n    from orders\n    select id, product_id, ordered_at\n"
        "    order by id\n    limit 5\n"
        "table f1:\n    from chosen\n"
        + step.format(first, "chosen", "chosen", time[first])
        + f"    select:\n        id = chosen.id\n        product_id = {handed}.product_id\n"
        "        ordered_at = chosen.ordered_at\n"
        "query order_prices:\n    from f1\n"
        + step.format(second, "f1", "f1", time[second])
        + f"    select id = f1.id, chosen_at = other.{time[second]}\n"
    )
    # The second JOIN reads the key as the first one hands it on: that of `prices` is a Decimal.
    decimal = (first, handed) == ("prices", "other")
    types = ("Int", "Decimal(12,2)")
    sql = _asof_keys(tmp_path, dialect, *types, source=source)
    windows = 2 if dialect == "postgres" else 0 if decimal else 1
    assert sql.count(" OVER (") == windows
    assert sql.count("NOT (EXISTS (") == 2 - windows
    # Only a window reads the step before it twice.
    stored = sql.count(" LIMIT 18446744073709551615), ")
    assert stored == (dialect == "mysql" and first == "prices" and not decimal)


def test_a_postgres_asof_join_reads_a_char_key_as_text(tmp_path: Path) -> None:
    """A char(n) beside a varchar compares without the spaces at the end of the varchar, so its
    every read has the cast that the plain JOIN gives it: the key and the group of the bound."""

    sql = _asof_keys(tmp_path, "postgres", "char(5)", "varchar(40)")
    read = re.compile(r'(CAST\()?"(?:m0|e)"\."product_id"( AS pg_catalog\.text\))?')
    casts = [match.groups() for match in read.finditer(sql)]
    assert casts == [("CAST(", " AS pg_catalog.text)")] * 5
    assert '"x"."product_id" = "lb"."k0"' in sql and " OVER (" in sql


@pytest.mark.parametrize("dialect", DIALECTS)
@pytest.mark.parametrize(
    "line",
    [
        "    where coalesce(price.amount_cents, 0) in (0, 7)\n",
        "    let cheap = coalesce(price.amount_cents, 0) in (0, 7)\n    where cheap\n",
        "    let next = orders\n    left join next on next.id == orders.id"
        " and coalesce(price.amount_cents, 0) in (0, 7)\n",
    ],
    ids=["where", "let", "a later on"],
)
def test_a_project_emits_a_scalar_form_beside_an_asof_join(
    tmp_path: Path, dialect: str, line: str
) -> None:
    """The form reads the chosen row: it stands behind the whole test that chooses it."""
    from pietto.compiler import compile_sql

    source = CANONICAL.replace("postgres.table", f"{dialect}.table")
    root = cli_public.project(
        tmp_path,
        {
            "main.pietto": source.replace(
                "    select order_id", line + "    select order_id"
            ),
            "contract.json": project_contract(dialect),
        },
    )
    emission = compile_sql(
        root,
        module="main.pietto",
        kind="query",
        name="order_prices",
        dialect=dialect,
        emission_contract="contract.json",
    )
    document = json.loads(emission.document)
    assert document["status"] == "VERIFIED", document
    chosen, _, after = document["sql"].rpartition("COALESCE(")
    # The rows of PostgreSQL's window are a FULL JOIN, which has the key, the time and the side so.
    assert chosen.count("COALESCE(") == (3 if dialect == "postgres" else 0)
    assert " IN (" in after
    assert _for(dialect, '"m1"."valid_from" = "w"."best" AND ') in chosen
    assert chosen.count(" LEFT JOIN ") == (2 if "next" in line else 1)


_INTS = {"id": "Int", "x": "Int?", "y": "Int?"}


@pytest.mark.parametrize("mode", ("file", "project"))
@pytest.mark.parametrize(
    ("on", "rest"),
    (
        ("lhs.x == rhs.x", "where lhs.y == rhs.id\n    select a = lhs.id, b = rhs.id"),
        (
            "lhs.x == rhs.x and lhs.y == rhs.y",
            "where lhs.id > 1\n    select a = lhs.id, b = rhs.id",
        ),
        (
            "lhs.x == rhs.y",
            "where lhs.x in (lhs.y,) and rhs.id > 1\n    select a = lhs.id, b = rhs.id",
        ),
        (
            "lhs.x == rhs.x",
            "where lhs.y > 1 and rhs.y > 1\n    select a = lhs.y, b = rhs.y\n"
            "    qualify count() window(partition by lhs.y, rhs.y) > 0 and lhs.y < rhs.y",
        ),
        (
            "lhs.x == rhs.y",
            "where lhs.id > 0\n    select a = lhs.id, b = rhs.id\n"
            "    order by rhs.id, lhs.id\n    limit 100",
        ),
    ),
    ids=("compared", "two equalities", "one input", "behind a window", "limit"),
)
def test_mysql_writes_a_full_join_as_two_joins_under_any_condition(
    tmp_path: Path, mode: str, on: str, rest: str
) -> None:
    """The conditions drop rows without a partner, and an ordinary JOIN would give the same rest. But
    MySQL may then look for the rows of each row by an index in place of a hash join."""
    body = f"query q:\n    from lhs\n    full join rhs on {on}\n    {rest}\n"
    assert "UNION ALL" in _mysql_join_sql(tmp_path, mode, body)


def test_mysql_keeps_a_full_join_below_a_distinct_that_a_join_reads(
    tmp_path: Path,
) -> None:
    """The condition after the later JOIN is none of the FULL JOIN's on MySQL."""
    text = (
        "table pairs:\n    from lhs\n    full join rhs on lhs.x == rhs.x\n"
        "    select a = lhs.id, b = rhs.id, y = lhs.y\n"
        + "\ntable once:\n    from pairs\n    select distinct a, b, y\n"
        + "\nquery q:\n    from once\n    right join last on last.id == once.a\n"
        "    where once.y > 1\n    select last.id\n"
    )
    assert "UNION ALL" in _mysql_join_sql(tmp_path, "project", text)


def _mysql_join_sql(
    root: Path,
    mode: str,
    body: str,
    fields: dict[str, str] = _INTS,
    tables: tuple[str, ...] = ("lhs", "rhs", "last"),
) -> str:
    """MySQL's SQL of the query `q` over three sources of one shape, without the names that
    a file gives its database."""
    shape = "".join(
        f"    {name}: {kind.replace('Decimal', 'Decimal(6, 2)').replace('?', ' | None')}\n"
        for name, kind in fields.items()
    )
    text = (
        f"shape Row:\n{shape}    row_key = unique(id)\n\n"
        + "".join(
            f'source {name}: Row = mysql.table("app.{name}")\n\n' for name in tables
        )
        + body
    )
    root.mkdir(exist_ok=True)
    if mode == "file":
        run = cli_public.emit_sql(root, text, "mysql")
        assert run.code == 0, run.err
        return run.text
    sources = [projects.source("mysql", "main.pietto", name, fields) for name in tables]
    projects.write(root, {"main.pietto": text}, projects.contract("mysql", *sources))
    emission = compile_sql(
        root,
        module="main.pietto",
        kind="query",
        name="q",
        dialect="mysql",
        emission_contract="contract.json",
    )
    document = json.loads(emission.document)
    assert document["status"] == "VERIFIED", document
    return document["sql"]

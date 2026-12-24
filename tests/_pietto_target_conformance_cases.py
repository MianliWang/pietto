"""Six finite, independently specified target controls; no resource acquisition."""

from __future__ import annotations

from collections import Counter
from datetime import datetime
from decimal import Decimal
import json
import hashlib
import math
from typing import Any
from uuid import UUID
import _pietto_sql_emission as emission
import _pietto_sql_emission_parameters as emission_parameters
import _pietto_sql_emission_public as emission_public
from _pietto_mysql_native_prepared import API, verify_native

TARGETS = ("postgres", "mysql")
SLICE2_CASE_IDS = (
    "A_legacy",
    "B_result",
    "C_parameters",
    "D_diagnostics",
    "E_recovery",
    "F_privilege_cleanup",
)
CASE_IDS = (
    *SLICE2_CASE_IDS,
    *sorted((*emission.VARIANTS, "Q_native_lifecycle")),
    emission.CONSOLE_CASE,
)
BIG = 9007199254740993
TEXT = "雪?%s e\u0301 😀"
MEANING_VARIANTS = frozenset({"timestamp_meaning", "uuid_meaning"})
MEANING_TIMESTAMPS = (
    datetime(1969, 12, 31, 23, 59, 59, 999999),
    datetime(1969, 12, 31, 23, 59, 59, 999999),
    datetime(1970, 1, 1),
    datetime(1970, 1, 1, 0, 0, 0, 1),
)
MEANING_UUID_HEX = (
    "00112233445566778899aabbccddeeff",
    "00112233445566778899aabbccddeeff",
    "00000000000000000000000000000000",
    "ffffffffffffffffffffffffffffffff",
)


def legacy_source(target: str) -> str:
    """Rows of one table beside each pair of types that MySQL 8.4 compares wrongly through
    an index of the narrower one: it rounds 1.5 to 2 and 23:59:59.5 to the next day, and
    finds one of the two integers that are one DOUBLE; and beside two unlike numbers that
    its hash join finds equal: it reads the longer one as the largest value of the other's
    type, which has fewer digits in MySQL than in Pietto where a name gives the 5. The last
    two tests spell one day in two ways, which MySQL compares as texts, and one holds a time
    that a Date drops."""
    if target not in TARGETS:
        raise ValueError("unknown target")
    return (
        "shape LegacyRow:\n    id: Int\n"
        "shape LegacyPair:\n    id: Int\n    whole: Int\n    tenth: Decimal(10, 1)\n"
        "    day: Date\n    stamp: Timestamp\n    instant: Timestamp\n    ratio: Float\n    code: Any\n"
        "shape LegacyDigits:\n    id: Int\n    whole: Decimal(12, 0)\n    fine: Decimal(12, 2) | None\n"
        f'source source_rows: LegacyRow = {target}.table("phase66_rows")\n'
        f'source pairs: LegacyPair = {target}.table("phase66_pairs")\n'
        f'source keys: LegacyPair = {target}.table("phase66_pairs")\n'
        f'source digits: LegacyDigits = {target}.table("phase66_digits")\n'
        f'source wholes: LegacyDigits = {target}.table("phase66_digits")\n'
        "bound: Int = 5\n"
        "table legacy_rows:\n    from source_rows\n"
        "    inner join pairs on pairs.id == source_rows.id\n"
        "    inner join digits on digits.id == source_rows.id\n"
        "    left join wholes on wholes.whole == coalesce(digits.fine, bound)\n"
        '    where pairs.tenth == 1.5 and pairs.instant == "2024-01-31 23:59:59.5"'
        " and pairs.ratio == 9007199254740992.0"
        " and not any(key.whole == pairs.tenth for key in keys)"
        " and not any(key.day == pairs.instant for key in keys)"
        " and not any(key.stamp == pairs.instant for key in keys)"
        " and any(key.whole == pairs.ratio for key in keys)"
        " and not any(key.code == pairs.tenth for key in keys)"
        " and wholes.id is None"
        " and not any(key.whole == max(digits.fine, bound) for key in wholes)"
        ' and coalesce(pairs.day, pairs.day) == "2024-02-01"'
        ' and coalesce(pairs.day, pairs.day) == "2024-02-01 10:00:00"\n'
        "    select:\n        id = source_rows.id\n"
    )


def legacy_sql(target: str) -> str:
    if target == "postgres":
        return (
            'SELECT\n    "source_rows"."id" AS "id"\n'
            'FROM "phase66_rows" AS "source_rows"\n'
            'INNER JOIN "phase66_pairs" AS "pairs" ON "pairs"."id" = "source_rows"."id"\n'
            'INNER JOIN "phase66_digits" AS "digits" ON "digits"."id" = "source_rows"."id"\n'
            'LEFT JOIN "phase66_digits" AS "wholes" ON "wholes"."whole" = COALESCE("digits"."fine", 5)\n'
            """WHERE ((((((((((("pairs"."tenth" = 1.5) AND ("pairs"."instant" = '2024-01-31 23:59:59.5'))"""
            ' AND ("pairs"."ratio" = 9007199254740992.0))'
            ' AND (NOT EXISTS (SELECT 1 FROM "phase66_pairs" AS "_pietto_value_1"'
            ' WHERE "_pietto_value_1"."whole" = "pairs"."tenth")))'
            ' AND (NOT EXISTS (SELECT 1 FROM "phase66_pairs" AS "_pietto_value_2"'
            ' WHERE "_pietto_value_2"."day" = "pairs"."instant")))'
            ' AND (NOT EXISTS (SELECT 1 FROM "phase66_pairs" AS "_pietto_value_3"'
            ' WHERE "_pietto_value_3"."stamp" = "pairs"."instant")))'
            ' AND EXISTS (SELECT 1 FROM "phase66_pairs" AS "_pietto_value_4"'
            ' WHERE "_pietto_value_4"."whole" = "pairs"."ratio"))'
            ' AND (NOT EXISTS (SELECT 1 FROM "phase66_pairs" AS "_pietto_value_5"'
            ' WHERE "_pietto_value_5"."code" = "pairs"."tenth")))'
            ' AND ("wholes"."id" IS NULL))'
            ' AND (NOT EXISTS (SELECT 1 FROM "phase66_digits" AS "_pietto_value_6"'
            ' WHERE "_pietto_value_6"."whole" ='
            ' (CASE WHEN ("digits"."fine" < 5) THEN 5 ELSE "digits"."fine" END))))'
            """ AND (COALESCE("pairs"."day", "pairs"."day") = '2024-02-01'))"""
            """ AND (COALESCE("pairs"."day", "pairs"."day") = '2024-02-01 10:00:00')"""
        )
    most = "(CASE WHEN (`digits`.`fine` < 5) THEN 5 ELSE `digits`.`fine` END)"
    return (
        "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on,"
        "index_merge_intersection=off') */\n"
        "    `source_rows`.`id` AS `id`\nFROM `phase66_rows` AS `source_rows`\n"
        "INNER JOIN `phase66_pairs` AS `pairs` ON `pairs`.`id` = `source_rows`.`id`\n"
        "INNER JOIN `phase66_digits` AS `digits` ON `digits`.`id` = `source_rows`.`id`\n"
        "LEFT JOIN `phase66_digits` AS `wholes` ON `wholes`.`whole` = COALESCE(`digits`.`fine`, 5)"
        " AND `wholes`.`whole` <= COALESCE(`digits`.`fine`, 5)"
        " AND `wholes`.`whole` >= COALESCE(`digits`.`fine`, 5)\n"
        "WHERE (((((((((((`pairs`.`tenth` = 1.5)"
        " AND (`pairs`.`instant` = TIMESTAMP '2024-01-31 23:59:59.500000'"
        " AND CAST(`pairs`.`instant` AS DATETIME(6)) = TIMESTAMP '2024-01-31 23:59:59.500000'))"
        " AND (`pairs`.`ratio` = 9007199254740992.0))"
        " AND (NOT EXISTS (SELECT 1 FROM `phase66_pairs` AS `_pietto_value_1`"
        " WHERE `_pietto_value_1`.`whole` = `pairs`.`tenth`"
        " AND `_pietto_value_1`.`whole` <= `pairs`.`tenth`"
        " AND `_pietto_value_1`.`whole` >= `pairs`.`tenth`)))"
        " AND (NOT EXISTS (SELECT 1 FROM `phase66_pairs` AS `_pietto_value_2`"
        " WHERE `_pietto_value_2`.`day` = `pairs`.`instant`"
        " AND CAST(`_pietto_value_2`.`day` AS DATETIME(6)) = `pairs`.`instant`)))"
        " AND (NOT EXISTS (SELECT 1 FROM `phase66_pairs` AS `_pietto_value_3`"
        " WHERE `_pietto_value_3`.`stamp` = `pairs`.`instant`"
        " AND CAST(`_pietto_value_3`.`stamp` AS DATETIME(6)) = CAST(`pairs`.`instant` AS DATETIME(6)))))"
        " AND EXISTS (SELECT 1 FROM `phase66_pairs` AS `_pietto_value_4`"
        " WHERE CAST(`_pietto_value_4`.`whole` AS DOUBLE) = (`pairs`.`ratio` + 0.0)))"
        " AND (NOT EXISTS (SELECT 1 FROM `phase66_pairs` AS `_pietto_value_5`"
        " WHERE `_pietto_value_5`.`code` = `pairs`.`tenth`"
        " AND COALESCE(`_pietto_value_5`.`code` = `pairs`.`tenth`))))"
        " AND (`wholes`.`id` IS NULL))"
        " AND (NOT EXISTS (SELECT 1 FROM `phase66_digits` AS `_pietto_value_6`"
        f" WHERE `_pietto_value_6`.`whole` = {most}"
        f" AND `_pietto_value_6`.`whole` <= {most} AND `_pietto_value_6`.`whole` >= {most})))"
        " AND (COALESCE(`pairs`.`day`, `pairs`.`day`) = DATE '2024-02-01'))"
        " AND (COALESCE(`pairs`.`day`, `pairs`.`day`) = DATE '2024-02-01')"
    )


def control(target: str, case: str) -> tuple[str, tuple[object, ...]]:
    if case == "B_result":
        return "SELECT id, note FROM phase66_control_rows ORDER BY seq", ()
    if case == "C_parameters":
        if target == "postgres":
            return "SELECT $1::bigint AS a, $2::text AS txt, $1::bigint AS again", (
                BIG,
                TEXT,
            )
        return (
            "SELECT CAST(? AS SIGNED) AS a, CAST(? AS CHAR CHARACTER SET utf8mb4) AS txt, CAST(? AS SIGNED) AS again",
            (BIG, TEXT, BIG),
        )
    raise ValueError("unknown control")


def setup(target: str) -> tuple[tuple[str, tuple[object, ...]], ...]:
    markers = ("$1", "$2", "$3") if target == "postgres" else ("?", "?", "?")
    return (
        (
            ("CREATE TABLE phase66_rows (id BIGINT NOT NULL)", ()),
            ("INSERT INTO phase66_rows VALUES (1), (1)", ()),
            (
                "CREATE TABLE phase66_control_rows (seq INTEGER NOT NULL, id BIGINT NOT NULL, note VARCHAR(64))",
                (),
            ),
            (
                f"INSERT INTO phase66_control_rows VALUES ({', '.join(markers)})",
                (1, 7, None),
            ),
            (
                f"INSERT INTO phase66_control_rows VALUES ({', '.join(markers)})",
                (2, 7, None),
            ),
            (
                f"INSERT INTO phase66_control_rows VALUES ({', '.join(markers)})",
                (3, BIG, TEXT),
            ),
            ("CREATE TABLE phase66_diagnostic_rows (value VARCHAR(5))", ()),
        )
        + emission_setup(target)
        + native_setup(target)
        + pair_setup(target)
        + digits_setup()
        + row_domain_setup(target)
        + collect_setup(target)
        + retained_setup(target)
    )


def pair_setup(target):
    """The columns of `legacy_source`'s pairs, each narrower one with an index."""
    stamp = "TIMESTAMP" if target == "postgres" else "DATETIME"
    return (
        (
            "CREATE TABLE phase66_pairs (id BIGINT NOT NULL, whole BIGINT NOT NULL, "
            "tenth DECIMAL(10,1) NOT NULL, day DATE NOT NULL, "
            f"stamp {stamp}(0) NOT NULL, instant {stamp}(6) NOT NULL, "
            "ratio DOUBLE PRECISION NOT NULL, code BIGINT NOT NULL)",
            (),
        ),
        *(
            (f"CREATE INDEX phase66_pairs_{name} ON phase66_pairs ({name})", ())
            for name in ("whole", "day", "stamp", "code")
        ),
        (
            "INSERT INTO phase66_pairs VALUES (1, 2, 1.5, '2024-02-01', "
            "'2024-02-01 00:00:00', '2024-01-31 23:59:59.5', 9007199254740992, 2), "
            "(2, 9007199254740993, 0, '2024-01-01', "
            "'2024-01-01 00:00:00', '2024-01-01 00:00:00', 0, 0)",
            (),
        ),
    )


def digits_setup():
    """The columns of `legacy_source`'s digits, with the largest value of `fine`."""
    return (
        (
            "CREATE TABLE phase66_digits (id BIGINT NOT NULL, whole DECIMAL(12,0) NOT NULL, "
            "fine DECIMAL(12,2))",
            (),
        ),
        (
            "INSERT INTO phase66_digits VALUES (1, 25000000000, 9999999999.99), (2, 7, 1)",
            (),
        ),
    )


def native_setup(target):
    quote = '"' if target == "postgres" else chr(96)

    def identifier(value):
        return quote + value.replace(quote, quote * 2) + quote

    columns = ", ".join(
        identifier(name) + " BIGINT" + (" NOT NULL" if i < 3 else "")
        for i, name in enumerate(('%s"', '?"', "%s", "neighbor"))
    )
    return (
        (f"CREATE TABLE {identifier('phase66 native')} ({columns})", ()),
        (f"CREATE TABLE {identifier('phase66 native empty')} ({columns})", ()),
        (
            f"INSERT INTO {identifier('phase66 native')} VALUES (11,99,7,NULL),(11,99,7,NULL)",
            (),
        ),
    )


def row_domain_setup(target):
    """C06 physical row domains, appended after every inherited relation.

    PostgreSQL: a keyed parent whose INHERITS child repeats key 1, a view over
    the parent alone, and a SMALLINT LIST-partitioned root. MySQL has no
    inheritance: its declared family is a view over two separately keyed tables,
    beside the same parent-only view and partitioned root. Every row below is the
    oracle; the query role's grants are issued after this setup.
    """
    if target == "postgres":
        return (
            ('CREATE TABLE "phase66 parent" ("id" BIGINT NOT NULL PRIMARY KEY)', ()),
            ('CREATE TABLE "phase66 child" () INHERITS ("phase66 parent")', ()),
            ('INSERT INTO "phase66 parent" VALUES (1), (2)', ()),
            ('INSERT INTO "phase66 child" VALUES (1)', ()),
            (
                'CREATE VIEW "phase66 parent only" AS SELECT "id" FROM ONLY "phase66 parent"',
                (),
            ),
            (
                'CREATE TABLE "phase66 part" ("id" SMALLINT NOT NULL) PARTITION BY LIST ("id")',
                (),
            ),
            (
                'CREATE TABLE "phase66 part one" PARTITION OF "phase66 part" FOR VALUES IN (1)',
                (),
            ),
            (
                'CREATE TABLE "phase66 part two" PARTITION OF "phase66 part" FOR VALUES IN (2)',
                (),
            ),
            ('INSERT INTO "phase66 part" VALUES (1), (1), (2)', ()),
        )
    return (
        ("CREATE TABLE `phase66 parent` (`id` BIGINT NOT NULL PRIMARY KEY)", ()),
        ("CREATE TABLE `phase66 child` (`id` BIGINT NOT NULL PRIMARY KEY)", ()),
        ("INSERT INTO `phase66 parent` VALUES (1), (2)", ()),
        ("INSERT INTO `phase66 child` VALUES (1)", ()),
        (
            "CREATE VIEW `phase66 family` AS SELECT `id` FROM `phase66 parent`"
            " UNION ALL SELECT `id` FROM `phase66 child`",
            (),
        ),
        (
            "CREATE VIEW `phase66 parent only` AS SELECT `id` FROM `phase66 parent`",
            (),
        ),
        (
            "CREATE TABLE `phase66 part` (`id` SMALLINT NOT NULL) PARTITION BY LIST"
            " (`id`) (PARTITION `one` VALUES IN (1), PARTITION `two` VALUES IN (2))",
            (),
        ),
        ("INSERT INTO `phase66 part` VALUES (1), (1), (2)", ()),
    )


def row_domain_expectation(target, variant):
    """(rows, labels, physical types, ordered) of one C06 row-domain witness.

    The declared parent/family domain keeps key 1 from both parent and child, so
    neither ONLY nor a parent-only uniqueness constraint narrows it; the view is
    the parent alone; the partition root is every partition's rows, and its
    offset RANGE of 40000 over a SMALLINT key reaches every preceding row. The
    first row in key order has no predecessor, so it alone returns the default.

    The window types are each target's own rule, never the observed server's:
    PostgreSQL's first_value keeps int2 and its anycompatible lag takes the int4
    literal 999999999; MySQL materializes the 6-character SMALLINT first_value
    as INT and the 10-character default (nine digits and a sign place) as BIGINT.
    """
    bigint = 20 if target == "postgres" else 8
    smallint = 21 if target == "postgres" else 2
    if variant == "inherited_parent":
        return [[_int("1")], [_int("1")], [_int("2")]], ("id",), [bigint], True
    if variant == "view_rows":
        return [[_int("1")], [_int("2")]], ("id",), [bigint], False
    if variant == "partitioned_root":
        return (
            [
                [_int("1"), _int("1"), _int("999999999")],
                [_int("1"), _int("1"), _int("1")],
                [_int("2"), _int("1"), _int("1")],
            ],
            ("id", "low", "high"),
            [smallint, smallint, 23] if target == "postgres" else [smallint, 3, 8],
            False,
        )
    raise ValueError("unknown row-domain variant")


# Phase71 S08 (AC-F7): the Collect relations, authored once. Each parent row
# is one `customers` row; `orders` and `payments` rows belong to the customer
# their `customer_id` names. Every expected value below comes from these rows
# and the hand-written COLLECT_SPECS, never from Pietto's SQL.
COLLECT_ROWS = {
    "customers": ((1, "A"), (1, "A"), (2, "B"), (3, "C"), (4, "D")),
    # id, customer_id, v, k (hidden NULLABLE key), note, price, small (int4)
    "orders": (
        (10, 1, 7, 2, ',{}"\\', Decimal("1.10"), 1),
        (11, 1, 7, None, "", Decimal("12.30"), 2),
        (12, 3, None, 1, "NULL", None, None),
        (13, 4, 9, 2, "雪 é 😀", Decimal("-0.01"), -2147483648),
        (14, 4, 8, 2, None, Decimal("0.00"), 2147483647),
        (15, 4, 5, 3, "x", Decimal("9999999.99"), 0),
        (16, None, 6, 1, "orphan", Decimal("-9999999.99"), -1),
    ),
    "payments": ((50, 4), (51, 4), (52, 1), (53, None)),
}
# (column, PostgreSQL type, leaf type, nullable) in declaration order.
COLLECT_COLUMNS = {
    "customers": (("id", "BIGINT", "Int", False), ("name", "TEXT", "Text", False)),
    "orders": (
        ("id", "BIGINT", "Int", False),
        ("customer_id", "BIGINT", "Int", True),
        ("v", "BIGINT", "Int", True),
        ("k", "BIGINT", "Int", True),
        ("note", 'TEXT COLLATE "C"', "Text", True),
        ("price", "NUMERIC(9,2)", "Decimal(9, 2)", True),
        ("small", "INTEGER", "Int", True),
    ),
    "payments": (
        ("id", "BIGINT", "Int", False),
        ("customer_id", "BIGINT", "Int", True),
    ),
}
# PostgreSQL array type OIDs of each child column, and of the parent columns.
COLLECT_ARRAY_OIDS = {"BIGINT": 1016, "INTEGER": 1007, "TEXT": 1009, "NUMERIC": 1231}


def collect_setup(target):
    """PostgreSQL only: MySQL refuses every Collect read, so nothing is loaded."""
    if target != "postgres":
        return ()
    statements: list[tuple[str, tuple[object, ...]]] = []
    for name, columns in COLLECT_COLUMNS.items():
        relation = '"' + emission.collect_relation(name) + '"'
        statements.append(
            (
                f"CREATE TABLE {relation} ("
                + ", ".join(
                    f'"{column}" {kind}' + ("" if nullable else " NOT NULL")
                    for column, kind, _, nullable in columns
                )
                + ")",
                (),
            )
        )
        markers = ", ".join(f"${i + 1}" for i in range(len(columns)))
        statements.extend(
            (f"INSERT INTO {relation} VALUES ({markers})", row)
            for row in COLLECT_ROWS[name]
        )
    return tuple(statements)


def collect_setup_parameters(target):
    """Independent expected parameters of collect_setup, in loading order."""
    if target != "postgres":
        return []

    def cell(value):
        if value is None:
            return dict(NULL)
        if type(value) is int:
            return _integer(str(value))
        if type(value) is str:
            return _text(value)
        return _decimal(str(value))

    result: list[list[Any]] = []
    for name in COLLECT_COLUMNS:
        result.append([])
        result.extend([cell(value) for value in row] for row in COLLECT_ROWS[name])
    return result


def retained_setup(target):
    if target != "postgres":
        return ()
    return tuple(
        (sql, ())
        for sql in (
            'CREATE TABLE "phase71 retained rows" (id bigint NOT NULL, other bigint)',
            'INSERT INTO "phase71 retained rows" VALUES (1,NULL),(2,NULL)',
            'CREATE TABLE "phase71 retained orders" (id bigint NOT NULL, customer_id bigint NOT NULL, total bigint NOT NULL, created_at bigint NOT NULL)',
            'INSERT INTO "phase71 retained orders" VALUES (10,1,100,1),(11,2,200,2)',
            'CREATE TABLE "phase71 retained tags" (id bigint NOT NULL, other bigint)',
            'INSERT INTO "phase71 retained tags" VALUES (1,NULL),(10,NULL),(99,NULL)',
        )
    )


def retained_expectation(variant):
    """Literal BAG and physical metadata, independently stated from the seed."""
    array = {"kind": "array", "items": [_integer("1"), _integer("2")]}
    if variant == "unnest":
        rows = [
            [
                _integer(str(parent)),
                _integer("10"),
                _integer("10"),
                _integer("2"),
                array,
            ]
            for parent in (1, 2)
        ]
        return (
            rows,
            ["parent_id", "child_id", "tag_id", "retained", "id"],
            [20, 20, 20, 20, 1016],
        )
    if variant == "outer":
        rows = [
            [_integer("1"), _integer("2"), array],
            [_integer("10"), dict(NULL), dict(NULL)],
            [_integer("99"), dict(NULL), dict(NULL)],
        ]
        return rows, ["id", "retained", "id"], [20, 20, 1016]
    raise ValueError("unknown retained collection variant")


def check_retained_refusal(document, variant):
    details = ["collect_not_admitted"] * 2
    if variant == "unnest":
        details.append("unnest_not_admitted")
    if document["status"] != "BLOCKED" or Counter(
        (b["code"], b["subject"]["detail"]) for b in document["blockers"]
    ) != Counter(("PIE-B1003", detail) for detail in details):
        raise ValueError("retained refusal taxonomy")


def check_retained_collection(observation, document, variant):
    rows, labels, types = retained_expectation(variant)
    if [m[0] for m in observation["metadata"]] != labels or [
        m[1] for m in observation["metadata"]
    ] != types:
        raise ValueError("retained physical metadata")
    scalar_labels = (
        ["id"] if variant == "outer" else ["parent_id", "child_id", "tag_id"]
    )
    columns = document["columns"]
    if [c["label"] for c in columns] != [*scalar_labels, "retained"]:
        raise ValueError("retained logical labels")
    integer = {"kind": "builtin", "name": "Int", "parameters": None}
    if any(c["logical_type"] != integer or c["nullable"] for c in columns[:-1]):
        raise ValueError("retained scalar metadata")
    nested = columns[-1]
    count = len(scalar_labels) + 1
    if (
        nested["representation"]
        != {
            "carrier": "pg_column_arrays_v1",
            "columns": [
                {"role": "count", "sql_symbol": count},
                {
                    "role": "field",
                    "child": 0,
                    "storage": {"kind": "pg_int8"},
                    "sql_symbol": count + 1,
                },
            ],
        }
        or nested["correspondence"]["sql_symbol"] != count
    ):
        raise ValueError("retained physical correspondence")
    if nested["nullable"] is not (variant == "outer") or nested["logical_type"] != {
        "kind": "collection",
        "name": None,
        "parameters": None,
        "element": [
            {"ordinal": 0, "label": "id", "logical_type": integer, "nullable": False}
        ],
    }:
        raise ValueError("retained nested metadata")
    if Counter(
        json.dumps(row, sort_keys=True) for row in observation["rows"]
    ) != Counter(json.dumps(row, sort_keys=True) for row in rows):
        raise ValueError("retained BAG or container value")


def collect_specs():
    """Each variant's program, restated by hand as the literal oracle's model:
    the lets it collects (closed or capturing the parent customer) and the
    parent's own ORDER and LIMIT."""
    import _pietto_execution_nested_oracle as model

    Let, Collect = model.Let, model.Collect
    asc, desc = False, True
    return {
        "closed": Collect((Let("bag", "orders", ("v",), (("v", asc),), False),)),
        "captured": Collect((Let("kids", "orders", ("v",), (("v", desc),)),)),
        "topk": Collect((Let("top", "orders", ("v",), (("v", desc),), limit=2),)),
        "ties": Collect(
            (Let("tied", "orders", ("id", "k"), (("k", asc),), False, limit=3),)
        ),
        "hidden_nullable_key": Collect(
            (
                Let("up", "orders", ("id",), (("k", asc), ("id", asc)), False, 3),
                Let("down", "orders", ("id",), (("k", desc), ("id", asc)), False, 3),
            )
        ),
        "siblings": Collect(
            (
                Let("items", "orders", ("id",), (("id", asc),)),
                Let("paid", "payments", ("id",), (("id", asc),)),
            )
        ),
        "distinct_let": Collect(
            (Let("values", "orders", ("v",), (("v", desc),), False, distinct=True),)
        ),
        "grouped_let": Collect(
            (
                Let(
                    "totals",
                    "orders",
                    ("customer_id",),
                    (("n", desc), ("customer_id", asc)),
                    False,
                    group="customer_id",
                ),
            )
        ),
        "parent_order_limit": Collect(
            (Let("kids", "orders", ("v",), (("v", desc),)),), (("id", desc),), 2
        ),
        "text_quoting": Collect((Let("notes", "orders", ("note",), (("id", asc),)),)),
        "int4_child": Collect((Let("smalls", "orders", ("small",), (("id", asc),)),)),
        "decimal_child": Collect(
            (Let("prices", "orders", ("price",), (("id", asc),)),)
        ),
    }


def collect_tables():
    """The authored rows as the literal oracle's typed tables."""
    import _pietto_execution_nested_oracle as model

    return {
        name: model.Table(
            emission.collect_relation(name),
            name,
            tuple(
                model.Column(column, leaf, nullable)
                for column, _, leaf, nullable in COLLECT_COLUMNS[name]
            ),
            COLLECT_ROWS[name],
        )
        for name in COLLECT_COLUMNS
    }


def collect_expectation(variant):
    """(expected parent segments, layout, physical type OIDs) of one variant.

    ``layout`` is the parent output: ``("id", None)``, then per Collect read
    ``(field label, child labels)``; the physical columns are the parent id,
    then each read's count and one array per child."""
    import _pietto_execution_nested_oracle as model

    spec = collect_specs()[variant]
    tables = collect_tables()
    types = {
        (name, column): kind.split("(")[0].split(" ")[0]
        for name, columns in COLLECT_COLUMNS.items()
        for column, kind, _, _ in columns
    }
    layout: list[tuple[str, Any]] = [("id", None)]
    physical = [20]
    for let in spec.lets:
        children = (*let.select, *(("n",) if let.group is not None else ()))
        layout.append((let.name, children))
        physical.append(20)
        physical.extend(
            COLLECT_ARRAY_OIDS[types.get((let.table, child), "BIGINT")]
            for child in children
        )
    return model.evaluate(spec, tables), layout, physical


def _collect_leaf(cell):
    """One typed scalar cell as its value; anything else fails closed."""
    kind = cell.get("kind") if type(cell) is dict else None
    if kind == "null" and set(cell) == {"kind"}:
        return None
    if set(cell) != {"kind", "value"}:
        raise ValueError("collect leaf cell")
    if kind == "int" and type(cell["value"]) is str:
        return int(cell["value"])
    if kind == "text" and type(cell["value"]) is str:
        return cell["value"]
    if kind == "decimal" and type(cell["value"]) is str:
        return Decimal(cell["value"])
    if kind == "bool" and type(cell["value"]) is bool:
        return cell["value"]
    raise ValueError("collect leaf cell kind")


def collect_records(rows, layout):
    """The observed parent rows as records: each Collect read's count and
    arrays are one list of child records. A count of 0 has every array NULL;
    a count of n has every array of exactly n items, so `[]` and one child
    whose fields are all None stay different."""
    records = []
    width = sum(1 if children is None else 1 + len(children) for _, children in layout)
    for row in rows:
        if type(row) is not list or len(row) != width:
            raise ValueError("collect row width")
        cells, record = iter(row), {}
        for label, children in layout:
            if children is None:
                record[label] = _collect_leaf(next(cells))
                continue
            count = next(cells)
            arrays: list[Any] = [next(cells) for _ in children]
            if (
                type(count) is not dict
                or count.get("kind") != "int"
                or set(count) != {"kind", "value"}
            ):
                raise ValueError("collect count cell")
            n = int(count["value"])
            if n == 0:
                if any(array != NULL for array in arrays):
                    raise ValueError("an empty collection has NULL arrays")
                record[label] = []
                continue
            if any(
                type(array) is not dict
                or set(array) != {"kind", "items"}
                or array["kind"] != "array"
                or type(array["items"]) is not list
                or len(array["items"]) != n
                for array in arrays
            ):
                raise ValueError("collect arrays are aligned with their count")
            record[label] = [
                {
                    child: _collect_leaf(array["items"][i])
                    for child, array in zip(children, arrays, strict=True)
                }
                for i in range(n)
            ]
        records.append(record)
    return records


def collect_cells(records, layout):
    """The physical row of each parent record (synthetic observations)."""
    from _pietto_target_conformance_observation import scalar

    rows = []
    for record in records:
        row = []
        for label, children in layout:
            if children is None:
                row.append(scalar(record[label]))
                continue
            value = record[label]
            row.append(_integer(str(len(value))))
            row.extend(
                {"kind": "array", "items": [scalar(item[c]) for item in value]}
                if value
                else dict(NULL)
                for c in children
            )
        rows.append(row)
    return rows


def check_collect_case(observation, document, variant):
    """The independent Collect oracle for one VERIFIED PostgreSQL submission:
    positional labels and array type OIDs, each published nested column, and
    the parent rows against the hand-stated program over the authored rows
    (tie groups unordered, each parent judged on its own: F-4)."""
    import _pietto_execution_nested_oracle as model

    expected, layout, physical = collect_expectation(variant)
    labels = [
        name
        for label, children in layout
        for name in ((label,) if children is None else (label, *children))
    ]
    metadata = observation["metadata"]
    if [m[0] for m in metadata] != labels or [m[1] for m in metadata] != physical:
        raise ValueError("collect positional physical metadata mismatch")
    if [
        (
            c["label"],
            c["logical_type"]["kind"],
            None
            if c["logical_type"]["kind"] != "collection"
            else tuple(e["label"] for e in c["logical_type"]["element"]),
        )
        for c in document["columns"]
    ] != [
        (label, "builtin" if children is None else "collection", children)
        for label, children in layout
    ]:
        raise ValueError("collect positional logical metadata mismatch")
    reasons = model.check(collect_records(observation["rows"], layout), expected)
    if reasons:
        raise ValueError("collect rows mismatch: " + "; ".join(reasons[:3]))


def emission_setup(target):
    if target == "postgres":
        columns = '"order.id" BIGINT NOT NULL, "flag value" BOOLEAN, "text `""é" TEXT COLLATE "C" NOT NULL, "amount value" NUMERIC(9,2) NOT NULL, "ratio value" DOUBLE PRECISION NOT NULL'
        safe_columns = '"order.id" INTEGER NOT NULL, "flag value" BOOLEAN, "text `""é" TEXT COLLATE "C" NOT NULL, "amount value" NUMERIC(9,2) NOT NULL, "ratio value" DOUBLE PRECISION NOT NULL'
        names = ('"phase66 source é"', '"phase66 empty é"')
        safe_names = ('"phase66 safe int source"', '"phase66 safe int empty"')
        timestamp_name, uuid_name = (
            '"phase66 timestamp source"',
            '"phase66 uuid source"',
        )
        timestamp_type, uuid_type = "TIMESTAMP(6)", "UUID"
        parameters = "$1, $2, $3, $4, $5"
    else:
        columns = '`order.id` BIGINT NOT NULL, `flag value` TINYINT, `text ``"é` VARCHAR(64) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL, `amount value` DECIMAL(9,2) NOT NULL, `ratio value` DOUBLE NOT NULL'
        safe_columns = '`order.id` INT NOT NULL, `flag value` TINYINT, `text ``"é` VARCHAR(64) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL, `amount value` DECIMAL(9,2) NOT NULL, `ratio value` DOUBLE NOT NULL'
        names = ("`phase66 source é`", "`phase66 empty é`")
        safe_names = ("`phase66 safe int source`", "`phase66 safe int empty`")
        timestamp_name, uuid_name = (
            "`phase66 timestamp source`",
            "`phase66 uuid source`",
        )
        timestamp_type, uuid_type = "DATETIME(6)", "BINARY(16)"
        parameters = "?, ?, ?, ?, ?"
    timestamp_set_name = timestamp_name.replace(
        "timestamp source", "timestamp set source"
    )
    timestamp_set_values = (
        datetime(1969, 12, 31, 23, 59, 59, 999999),
        datetime(1969, 12, 31, 23, 59, 59, 999999),
        None,
        datetime(1970, 1, 1, 0, 0, 0, 1),
    )
    rows = (
        (
            BIG,
            True if target == "postgres" else 1,
            "trail 😀  ",
            Decimal("12.30"),
            -0.0,
        ),
        (
            BIG,
            True if target == "postgres" else 1,
            "trail 😀  ",
            Decimal("12.30"),
            -0.0,
        ),
        (0, False if target == "postgres" else 0, "A", Decimal("0.00"), 1.5),
        (1, None, "a ", Decimal("-0.01"), 0.0),
    )
    collision = '"p0"' if target == "postgres" else "`p0`"
    safe_rows = (
        (5, True if target == "postgres" else 1, "trail 😀  ", Decimal("12.30"), -0.0),
        (5, True if target == "postgres" else 1, "trail 😀  ", Decimal("12.30"), -0.0),
        (0, False if target == "postgres" else 0, "A", Decimal("0.00"), 1.5),
        (1, None, "a ", Decimal("-0.01"), 0.0),
    )
    uuid_values = tuple(
        UUID(hex=value) if target == "postgres" else bytes.fromhex(value)
        for value in MEANING_UUID_HEX
    )
    timestamp_rows = tuple(
        (*row[:4], value) for row, value in zip(rows, MEANING_TIMESTAMPS, strict=True)
    )
    uuid_rows = tuple(
        (*row[:4], value) for row, value in zip(rows, uuid_values, strict=True)
    )
    meaning_prefix = (
        '"order.id" BIGINT NOT NULL, "flag value" BOOLEAN, "text `""é" TEXT COLLATE "C" NOT NULL, "amount value" NUMERIC(9,2) NOT NULL, '
        if target == "postgres"
        else '`order.id` BIGINT NOT NULL, `flag value` TINYINT, `text ``"é` VARCHAR(64) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL, `amount value` DECIMAL(9,2) NOT NULL, '
    )
    meaning_ratio = '"ratio value"' if target == "postgres" else "`ratio value`"
    return (
        tuple((f"CREATE TABLE {name} ({columns})", ()) for name in names)
        + tuple((f"INSERT INTO {names[0]} VALUES ({parameters})", row) for row in rows)
        + ((f"CREATE TABLE {collision} ({columns})", ()),)
        + tuple((f"INSERT INTO {collision} VALUES ({parameters})", row) for row in rows)
        + tuple((f"CREATE TABLE {name} ({safe_columns})", ()) for name in safe_names)
        + tuple(
            (f"INSERT INTO {safe_names[0]} VALUES ({parameters})", row)
            for row in safe_rows
        )
        + (
            (
                f"CREATE TABLE {timestamp_name} ({meaning_prefix}{meaning_ratio} {timestamp_type} NOT NULL)",
                (),
            ),
        )
        + tuple(
            (f"INSERT INTO {timestamp_name} VALUES ({parameters})", row)
            for row in timestamp_rows
        )
        + (
            (
                f"CREATE TABLE {uuid_name} ({meaning_prefix}{meaning_ratio} {uuid_type} NOT NULL)",
                (),
            ),
        )
        + tuple(
            (f"INSERT INTO {uuid_name} VALUES ({parameters})", row) for row in uuid_rows
        )
        + ((f"CREATE TABLE {timestamp_set_name} (stamp {timestamp_type})", ()),)
        + tuple(
            (
                f"INSERT INTO {timestamp_set_name} VALUES ({'$1' if target == 'postgres' else '?'})",
                (value,),
            )
            for value in timestamp_set_values
        )
        + aggregate_setup(target)
    )


# Five modest fixed aggregation inputs. Every row below is the oracle for the
# aggregate cases; nothing here is read back out of an observation.
AGGREGATE_TABLE_ROWS = {
    "phase66 agg é": (
        (1, 10, True, "a", Decimal("1.00"), 1.5, 10),
        (1, None, True, "a", Decimal("1.00"), 1.5, 11),
        (2, 20, False, "A", Decimal("2.00"), 1.5, 12),
        (None, None, None, "a ", Decimal("1.00"), 1.5, 13),
        (3, 30, None, "😀", Decimal("-0.01"), 1.5, 14),
    ),
    "phase66 agg empty é": (),
    "phase66 agg trio é": (
        (1, 1, True, "a", Decimal("1.00"), 1.5, 20),
        (1, None, True, "a", Decimal("1.00"), 1.5, 21),
        (1, 1, True, "a", Decimal("1.00"), 1.5, 22),
    ),
    "phase66 agg nulls é": (
        (None, None, None, "n", Decimal("0.00"), 0.0, 30),
        (None, None, None, "n", Decimal("0.00"), 0.0, 31),
    ),
    "phase66 agg keys é": (
        (0, None, None, "k", Decimal("0.00"), 0.0, 10),
        (1, None, None, "k", Decimal("0.00"), 0.0, 11),
        (1, None, None, "k", Decimal("0.00"), 0.0, 98),
        (None, None, None, "k", Decimal("0.00"), 0.0, 99),
    ),
    # Slice10 R18: the exact published DISTINCT witness [1, 1, NULL, NULL].
    "phase66 agg dupes é": (
        (1, 1, None, "d", Decimal("0.00"), 0.0, 40),
        (1, 1, None, "d", Decimal("0.00"), 0.0, 41),
        (None, None, None, "d", Decimal("0.00"), 0.0, 42),
        (None, None, None, "d", Decimal("0.00"), 0.0, 43),
    ),
    # Slice11 R22/C17: SA.key = [1, 1, NULL] against SB.key = [1, NULL, NULL];
    # SA.value = [1, 2, NULL] is the membership right A, (value, label) pairs
    # differ only as full tuples, SC carries the common-class multiplicity
    # partner [1, 1, 1, NULL, NULL, NULL] and SL the membership left [1, 1, 2, NULL].
    "phase66 set left é": (
        (1, 1, True, "a", Decimal("1.25"), 1.5, 60),
        (1, 2, True, "b", Decimal("2.50"), -0.0, 61),
        (None, None, None, "c", Decimal("1.25"), 0.0, 62),
    ),
    "phase66 set right é": (
        (1, 1, False, "b", Decimal("1.25"), 1.5, 70),
        (None, 2, False, "a", Decimal("2.50"), 0.0, 71),
        (None, None, None, "c", Decimal("9.99"), 0.0, 72),
    ),
    "phase66 set sextet é": tuple(
        (key, key, None, "s", Decimal("0.00"), 0.0, 80 + i)
        for i, key in enumerate((1, 1, 1, None, None, None))
    ),
    "phase66 set outer é": tuple(
        (key, key, None, "l", Decimal("0.00"), 0.0, 90 + i)
        for i, key in enumerate((1, 1, 2, None))
    ),
}


def aggregate_setup_parameters(target):
    """Independent expected insertion order for the five aggregation relations."""
    result: list[list[Any]] = []
    for rows in AGGREGATE_TABLE_ROWS.values():
        result.append([])
        for row in rows:
            result.append(
                [
                    _maybe(row[0]),
                    _maybe(row[1]),
                    _bool(target, row[2]),
                    _text(str(row[3])),
                    _decimal(str(row[4])),
                    {"kind": "float", "value": float(row[5]).hex()},
                    _integer(str(row[6])),
                ]
            )
    return result


def aggregate_setup(target):
    """One shared column shape over the five fixed aggregation relations."""
    if target == "postgres":
        columns = (
            '"group key" BIGINT, "value é" BIGINT, "flag value" BOOLEAN, '
            '"text `""é" TEXT COLLATE "C" NOT NULL, '
            '"amount value" NUMERIC(9,2) NOT NULL, '
            '"ratio value" DOUBLE PRECISION NOT NULL, "row id" BIGINT NOT NULL'
        )
        quote, markers = '"', ", ".join(f"${i + 1}" for i in range(7))
    else:
        columns = (
            "`group key` BIGINT, `value é` BIGINT, `flag value` TINYINT, "
            '`text ``"é` VARCHAR(64) CHARACTER SET utf8mb4 '
            "COLLATE utf8mb4_0900_bin NOT NULL, "
            "`amount value` DECIMAL(9,2) NOT NULL, "
            "`ratio value` DOUBLE NOT NULL, `row id` BIGINT NOT NULL"
        )
        quote, markers = "`", ", ".join(["?"] * 7)
    statements: list[tuple[str, tuple[object, ...]]] = []
    for name, rows in AGGREGATE_TABLE_ROWS.items():
        relation = quote + name + quote
        statements.append((f"CREATE TABLE {relation} ({columns})", ()))
        for row in rows:
            flag = row[2]
            if target == "mysql" and flag is not None:
                flag = 1 if flag else 0
            statements.append(
                (
                    f"INSERT INTO {relation} VALUES ({markers})",
                    (row[0], row[1], flag, row[3], row[4], row[5], row[6]),
                )
            )
    return tuple(statements)


def emission_rows(target, *, empty=False):
    if empty:
        return []
    true = (
        {"kind": "bool", "value": True}
        if target == "postgres"
        else {"kind": "int", "value": "1"}
    )
    false = (
        {"kind": "bool", "value": False}
        if target == "postgres"
        else {"kind": "int", "value": "0"}
    )
    duplicate = [
        {"kind": "text", "value": "trail 😀  "},
        {"kind": "int", "value": "9007199254740993"},
        true,
        {"kind": "decimal", "value": "12.30"},
        {"kind": "float", "value": "-0x0.0p+0"},
    ]
    return [
        duplicate,
        duplicate,
        [
            {"kind": "text", "value": "A"},
            {"kind": "int", "value": "0"},
            false,
            {"kind": "decimal", "value": "0.00"},
            {"kind": "float", "value": "0x1.8000000000000p+0"},
        ],
        [
            {"kind": "text", "value": "a "},
            {"kind": "int", "value": "1"},
            {"kind": "null"},
            {"kind": "decimal", "value": "-0.01"},
            {"kind": "float", "value": "0x0.0p+0"},
        ],
    ]


def safe_int_emission_rows(target, *, empty=False):
    if empty:
        return []
    result = []
    for row, identifier in zip(emission_rows(target), (5, 5, 0, 1), strict=True):
        copied = [*row]
        copied[1] = {"kind": "int", "value": str(identifier)}
        result.append(copied)
    return result


def meaning_rows(target, variant):
    """Typed projected rows for the two qualified source-meaning witnesses."""
    if variant not in MEANING_VARIANTS:
        raise ValueError("unknown meaning variant")
    values = (
        [
            {"kind": "datetime", "value": value.isoformat()}
            for value in MEANING_TIMESTAMPS
        ]
        if variant == "timestamp_meaning"
        else [
            {
                "kind": "uuid" if target == "postgres" else "bytes",
                "value": value,
            }
            for value in MEANING_UUID_HEX
        ]
    )
    result = []
    for row, value in zip(emission_rows(target), values, strict=True):
        copied = [*row]
        copied[-1] = value
        result.append(copied)
    return result


def meaning_metadata(target, variant):
    if variant == "timestamp_meaning":
        physical = 1114 if target == "postgres" else 12
    elif variant == "uuid_meaning":
        physical = 2950 if target == "postgres" else 254
    else:
        raise ValueError("unknown meaning variant")
    return (
        [25, 20, 16, 1700, physical]
        if target == "postgres"
        else [253, 8, 1, 246, physical]
    )


def meaning_logical(variant):
    if variant not in MEANING_VARIANTS:
        raise ValueError("unknown meaning variant")
    return (
        *emission.LOGICAL[:4],
        "Timestamp" if variant == "timestamp_meaning" else "UUID",
    )


CHECKED_BIGINT_ROWS = {
    ("V_row_blocked", "int_overflow"): ("big", lambda value: value + 1),
    ("V_row_blocked", "unary_overflow"): ("negated", lambda value: -value),
    ("V_row_blocked", "modulo"): (
        "rest",
        lambda value: value % 2 if value >= 0 else -((-value) % 2),
    ),
}


def checked_bigint_expectation(target, case, variant):
    """The checked bigint operation over these ids stays inside signed 64 bits."""
    label, image = CHECKED_BIGINT_ROWS[case, variant]
    rows = [[_int(str(image(int(row[1]["value"]))))] for row in emission_rows(target)]
    return rows, label


BOOL_PROJECTIONS = {"between": "inside", "bool_comparison": "same"}


def bool_projection(target, variant):
    # flag == flag is true even for false, and unknown for NULL.
    rows = [
        [
            _bool(
                target,
                int(row[1]["value"]) in {0, 1}
                if variant == "between"
                else None
                if row[2] == NULL
                else True,
            )
        ]
        for row in emission_rows(target)
    ]
    return rows, BOOL_PROJECTIONS[variant], 16 if target == "postgres" else 8


def emission_setup_parameters(target):
    # Independent expected insertion order; never use the observer as an oracle.
    rows = [[row[1], row[2], row[0], row[3], row[4]] for row in emission_rows(target)]
    safe_rows = [
        [row[1], row[2], row[0], row[3], row[4]]
        for row in safe_int_emission_rows(target)
    ]
    timestamp_rows = [
        [row[1], row[2], row[0], row[3], row[4]]
        for row in meaning_rows(target, "timestamp_meaning")
    ]
    uuid_rows = [
        [row[1], row[2], row[0], row[3], row[4]]
        for row in meaning_rows(target, "uuid_meaning")
    ]
    return [
        [],
        [],
        *rows,
        [],
        *rows,
        [],
        [],
        *safe_rows,
        [],
        *timestamp_rows,
        [],
        *uuid_rows,
        [],
        [{"kind": "datetime", "value": "1969-12-31T23:59:59.999999"}],
        [{"kind": "datetime", "value": "1969-12-31T23:59:59.999999"}],
        [dict(NULL)],
        [{"kind": "datetime", "value": "1970-01-01T00:00:00.000001"}],
    ]


def chain_rows(target, *, empty=False):
    return [[*row, dict(row[1])] for row in emission_rows(target, empty=empty)]


# Slice6 implements the retained producer filter of these two inputs. Their source
# purpose is unchanged; the surviving rows are stated here independently, as the
# authored table rows whose `id` is strictly positive, never read back from SQL.
FILTERED_VARIANTS = {
    ("L_emission_blocked", "where_later"),
    ("O_named_later", "producer_filter"),
    # `id not in` the smallest id (0) keeps exactly the positive ids.
    ("L_relation_membership", "where_limit"),
}


def positive_id_rows(rows):
    return [row for row in rows if int(row[1]["value"]) > 0]


def row_result_rows(target, *, empty=False):
    """Independent three-valued oracle for one Slice6 stage pipeline.

    Columns are record_id, next_id, twice, positive, both, missing, same_text,
    ranged_text over the authored rows that survive `where id > 0`. `both` is
    `(id > 0) and flag`, so the row whose flag is NULL keeps an unknown result
    rather than false, `missing` is a non-null `flag is null` and `ranged_text` is
    `"a" <= text <= "b"`. Stated here, never read back from SQL.
    """
    if empty:
        return []
    true = (
        {"kind": "bool", "value": True}
        if target == "postgres"
        else {"kind": "int", "value": "1"}
    )
    false = (
        {"kind": "bool", "value": False}
        if target == "postgres"
        else {"kind": "int", "value": "0"}
    )
    duplicate = [
        {"kind": "int", "value": "5"},
        {"kind": "int", "value": "6"},
        {"kind": "int", "value": "12"},
        true,
        true,
        false,
        true,
        false,
    ]
    return [
        duplicate,
        duplicate,
        [
            {"kind": "int", "value": "1"},
            {"kind": "int", "value": "2"},
            {"kind": "int", "value": "4"},
            true,
            {"kind": "null"},
            true,
            true,
            true,
        ],
    ]


AND_TABLE = {
    ("true", "true"): "true",
    ("true", "false"): "false",
    ("true", "null"): "null",
    ("false", "true"): "false",
    ("false", "false"): "false",
    ("false", "null"): "false",
    ("null", "true"): "null",
    ("null", "false"): "false",
    ("null", "null"): "null",
}
OR_TABLE = {
    ("true", "true"): "true",
    ("true", "false"): "true",
    ("true", "null"): "true",
    ("false", "true"): "true",
    ("false", "false"): "false",
    ("false", "null"): "null",
    ("null", "true"): "true",
    ("null", "false"): "null",
    ("null", "null"): "null",
}
# Each output is one (left, right) operand pair; `self` reuses the row's own flag.
TRUTH_PAIRS = (
    (AND_TABLE, "self", "true"),
    (AND_TABLE, "self", "false"),
    (AND_TABLE, "self", "self"),
    (AND_TABLE, "true", "self"),
    (AND_TABLE, "false", "self"),
    (OR_TABLE, "self", "true"),
    (OR_TABLE, "self", "false"),
    (OR_TABLE, "self", "self"),
    (OR_TABLE, "true", "self"),
    (OR_TABLE, "false", "self"),
)


def truth_rows(target):
    """Explicit finite three-valued oracle; never Python `and`/`or` or truthiness."""

    def value(name):
        if name == "null":
            return {"kind": "null"}
        if target == "postgres":
            return {"kind": "bool", "value": name == "true"}
        return {"kind": "int", "value": "1" if name == "true" else "0"}

    rows = []
    for flag in ("true", "true", "false", "null"):
        rows.append(
            [
                value(
                    table[
                        (
                            flag if left == "self" else left,
                            flag if right == "self" else right,
                        )
                    ]
                )
                for table, left, right in TRUTH_PAIRS
            ]
        )
    return rows


def row_result_metadata(target):
    """Physical result metadata observed from the fixed targets, not desired tags."""
    return [23, 20, 20, *[16] * 5] if target == "postgres" else [3, *[8] * 7]


def fixed_rows(target, *, named=False, empty=False):
    """Independent typed oracles, never produced from compiler/public values."""
    if empty:
        return []
    if named:
        row = [
            {"kind": "int", "value": "11"},
            {"kind": "null"},
            {"kind": "int", "value": "17"},
            {"kind": "int", "value": "17"},
            {"kind": "float", "value": "0x1.8000000000000p+0"},
            {"kind": "float", "value": "-0x0.0p+0"},
            {"kind": "text", "value": "雪?%s $1"},
        ]
    else:
        row = [
            {"kind": "int", "value": "11"},
            {"kind": "null"},
            {"kind": "bool", "value": True}
            if target == "postgres"
            else {"kind": "int", "value": "1"},
            {"kind": "bool", "value": False}
            if target == "postgres"
            else {"kind": "int", "value": "0"},
            {"kind": "int", "value": "1"},
            {"kind": "float", "value": "0x1.0000000000000p+0"},
            {"kind": "int", "value": "0"},
            {"kind": "int", "value": "2"},
            {"kind": "int", "value": "-2"},
            {"kind": "float", "value": "0x0.0p+0"},
            {"kind": "float", "value": "-0x0.0p+0"},
            {"kind": "float", "value": "-0x1.8000000000000p+0"},
            {"kind": "int", "value": "9007199254740993"},
            {"kind": "int", "value": "17"},
            {"kind": "int", "value": "17"},
            {"kind": "text", "value": ""},
            {"kind": "text", "value": "a  "},
            {"kind": "text", "value": "雪e\u0301😀"},
            {"kind": "text", "value": "? %s $1"},
            {"kind": "text", "value": "\"'\\\n"},
        ]
    return [row, row]


# Independent JOIN oracles. Every multiset below is stated from the authored table
# rows alone -- never read back from emitted SQL, a public document or a server.
# The published source holds, in this order, id = BIG, BIG, 0 and 1.
def _int(value):
    return {"kind": "int", "value": value}


NULL = {"kind": "null"}
BIG_TEXT = "9007199254740993"


def values_expectation(target, variant):
    """The typed VALUES BAG, labels and carriers, by hand from the authored rows.

    Both targets execute `top`. Its duplicate row stays and its last row's
    NULLs keep their declared types. `let_join` matches the published ids 0 and
    1 with the VALUES rows 0 and 1, 1 (BIG has no partner); `zero_left_join`
    keeps every published id, BIG twice, with no partner in the zero-row let.
    `reads` keeps the three `let_join` rows, since `picked` holds rid 1 and
    the empty table `spare` has no row; `hit` tests each label against "y",
    `miss` each id against 1 and NULL, `kept` each text against no Text
    row, and `low` reads the one-row 0.
    """
    integer, text = (20, 25) if target == "postgres" else (8, 253)
    if variant == "reads":
        boolean = 16 if target == "postgres" else 8
        yes, no, zero = _bool(target, True), _bool(target, False), _int("0")
        rows = [
            [_int("0"), {"kind": "text", "value": "z"}, no, NULL, yes, zero],
            [_int("1"), NULL, NULL, no, yes, zero],
            [_int("1"), {"kind": "text", "value": "y"}, yes, no, yes, zero],
        ]
        types = [integer, text, boolean, boolean, boolean, integer]
        return rows, emission.VALUES_LABELS[variant], types
    if variant == "let_join":
        rows = [
            [_int("0"), {"kind": "text", "value": "z"}],
            [_int("1"), NULL],
            [_int("1"), {"kind": "text", "value": "y"}],
        ]
        return rows, emission.VALUES_LABELS[variant], [integer, text]
    if variant == "zero_left_join":
        rows = [[_int(BIG_TEXT), NULL]] * 2 + [[_int("0"), NULL], [_int("1"), NULL]]
        return rows, emission.VALUES_LABELS[variant], [integer, integer]
    one = [
        _int("1"),
        {"kind": "text", "value": "a"},
        {"kind": "float", "value": (0.5).hex()},
        _bool(target, True),
    ]
    return (
        [one, one, [_int("2"), NULL, NULL, NULL]],
        emission.VALUES_LABELS[variant],
        [20, 25, 701, 16] if target == "postgres" else [8, 253, 5, 8],
    )


def series_expectation(target, variant):
    """The series BAG, labels and bigint types, by hand from the authored call.

    Only PostgreSQL executes it; `joined` matches the published relation's ids
    0 and 1 (its two BIG rows have no partner) with the series 0, 1, 2.
    """
    del target
    if variant == "ascending":
        return [[_int("1")], [_int("2")], [_int("3")]], ("n",), [20]
    return [[_int("0"), _int("0")], [_int("1"), _int("1")]], ("n", "id"), [20, 20]


def join_rows(variant, target="postgres"):
    """The exact typed BAG each authored JOIN publishes, by hand."""
    if variant == "left_scalar_projections":
        matched = [
            _int("5"),
            _int("5"),
            _int("5"),
            _int("5"),
            _bool(target, False),
            _float(5.0),
            _bool(target, True),
        ]
        missing = [
            _int("0"),
            NULL,
            _int("0"),
            _int("0"),
            _bool(target, False),
            _float(0.0),
            _bool(target, False),
        ]
        one = [
            _int("1"),
            _int("1"),
            _int("1"),
            _int("1"),
            _bool(target, True),
            _float(1.0),
            _bool(target, True),
        ]
        return [matched] * 4 + [missing, one]
    if variant == "cross":
        # 4 x 4 ordered pairs; each left id appears once per right row.
        return (
            [[_int(BIG_TEXT)] for _ in range(8)] + [[_int("0")]] * 4 + [[_int("1")]] * 4
        )
    if variant == "inner":
        # id = BIG matches its two partners twice; 0 and 1 match once each.
        return [[_int(BIG_TEXT)] for _ in range(4)] + [[_int("0")], [_int("1")]]
    if variant == "semi":
        # Every left row has at least one partner; multiplicity is the left side's.
        return [[_int(BIG_TEXT)], [_int(BIG_TEXT)], [_int("0")], [_int("1")]]
    if variant == "anti":
        # Every left row has a partner, so the complement is empty.
        return []
    if variant == "left_marker":
        # `enriched` keeps id > 0, so the authored id = 0 row has no partner and
        # null-extends the retained source value, the literal, the computed value
        # and the LET result together.
        matched = [
            _int("5"),
            _int("5"),
            _int("1"),
            _int("6"),
            _int("6"),
        ]
        return (
            [matched] * 4
            + [[_int("0"), NULL, NULL, NULL, NULL]]
            + [[_int("1"), _int("1"), _int("1"), _int("2"), _int("2")]]
        )
    if variant == "right_accumulated":
        # `leftish` keeps id > 1, so the right rows 0 and 1 null-extend the
        # accumulated left side while BIG matches both retained left rows.
        return [[_int(BIG_TEXT), _int(BIG_TEXT)] for _ in range(4)] + [
            [NULL, _int("0")],
            [NULL, _int("1")],
        ]
    if variant == "via_refined":
        # The relationship equality on id, refined by an equal amount, keeps the
        # same matched pairs as the plain INNER self join.
        return [[_int(BIG_TEXT), _int(BIG_TEXT)] for _ in range(4)] + [
            [_int("0"), _int("0")],
            [_int("1"), _int("1")],
        ]
    if variant == "null_keys":
        # R09 minimum positive: left [1, 2, NULL] against right [2, NULL, 3]. 2
        # matches; 1 and 3 each null-extend the other side; the two NULL keys
        # never match each other, so they stay two distinct unmatched rows.
        return [
            [_int("2"), _int("2")],
            [_int("1"), NULL],
            [NULL, _int("3")],
            [NULL, NULL],
            [NULL, NULL],
        ]
    if variant in {"inner_nulls", "left_nulls", "right_nulls"}:
        # `same_value` over (row id, group key): left (10,1) (11,1) (12,2) (13,NULL)
        # (14,3), right (10,0) (11,1) (98,1) (99,NULL). Each 1 matches both 1s and
        # NULL matches NULL; LEFT adds 2 and 3, RIGHT adds 0, null-extended.
        matched = [
            [_int(a), _int(b), _int(c), _int(d)]
            for a, b, c, d in (
                ("10", "1", "11", "1"),
                ("10", "1", "98", "1"),
                ("11", "1", "11", "1"),
                ("11", "1", "98", "1"),
            )
        ] + [[_int("13"), NULL, _int("99"), NULL]]
        unmatched = {
            "inner_nulls": [],
            "left_nulls": [
                [_int("12"), _int("2"), NULL, NULL],
                [_int("14"), _int("3"), NULL, NULL],
            ],
            "right_nulls": [[NULL, NULL, _int("10"), _int("0")]],
        }
        return matched + unmatched[variant]
    if variant == "restricted":
        # FULL over the same retained left side: the matched BIG pairs plus the
        # two right-only rows. This corpus has no left-only partner, so the
        # left-preserving half stays witnessed by `left_marker`.
        return [[_int(BIG_TEXT), _int(BIG_TEXT)] for _ in range(4)] + [
            [NULL, _int("0")],
            [NULL, _int("1")],
        ]
    raise ValueError("unknown JOIN variant")


def join_metadata(target, variant):
    """Physical result metadata from each fixture's actual source carriers."""
    if variant == "left_scalar_projections":
        # CASE/COALESCE aggregate these signed INT operands without a widening CAST.
        return (
            [23, 23, 23, 23, 16, 701, 16]
            if target == "postgres"
            else [3, 3, 3, 3, 8, 5, 8]
        )
    if variant == "left_marker":
        return [
            23 if target == "postgres" else 3,
            23 if target == "postgres" else 3,
            20 if target == "postgres" else 8,
            20 if target == "postgres" else 8,
            20 if target == "postgres" else 8,
        ]
    width = len(emission.JOIN_LABELS[variant])
    return [20 if target == "postgres" else 8] * width


# The two inputs whose only remaining restriction was the JOIN family. Each one
# self joins its own source on a non-null identity, so every authored row matches
# its own duplicates. Stated independently from the authored rows.
MIGRATED_JOIN_ROWS = {
    ("O_named_later", "self_join"): [[_int(BIG_TEXT)] for _ in range(4)]
    + [[_int("0")], [_int("1")]],
    ("V_row_blocked", "match_join"): [[_int(BIG_TEXT)] for _ in range(4)]
    + [[_int("0")], [_int("1")]],
    # The let reads only `p0`, which holds the published rows: the INNER oracle.
    ("L_let_relations", "hidden_join"): [[_int(BIG_TEXT)] for _ in range(4)]
    + [[_int("0")], [_int("1")]],
    # The ids [BIG, BIG, 0, 1] ordered and limited to three are 0, 1, BIG; the
    # filters then keep 0, 1 and 1, BIG. A filter moved below the LIMIT would
    # keep a second BIG instead.
    ("L_let_relations", "diamond_limit"): [
        [_int("0")],
        [_int("1")],
        [_int("1")],
        [_int(BIG_TEXT)],
    ],
}
MIGRATED_JOIN_LABELS = {
    ("O_named_later", "self_join"): ("id",),
    ("V_row_blocked", "match_join"): ("record_id",),
    ("L_let_relations", "hidden_join"): ("a",),
    ("L_let_relations", "diamond_limit"): ("a",),
}


def _bool(target, value):
    if value is None:
        return dict(NULL)
    if target == "postgres":
        return {"kind": "bool", "value": value}
    return {"kind": "int", "value": "1" if value else "0"}


# The chain rows' flags in authored order and each candidate relation of
# L_relation_membership/select_truth, stated from the fixture, never from SQL.
MEMBERSHIP_FLAGS = ("true", "true", "false", "null")
MEMBERSHIP_CANDIDATES = {
    "none": (),
    "true": ("true", "true"),
    "null": ("null",),
    "all": MEMBERSHIP_FLAGS,
}
NOT_TABLE = {"true": "false", "false": "true", "null": "null"}


def _membership(value, candidates):
    """SQL three-valued `IN` as its finite rules: no candidate is false; a
    non-NULL match is true; otherwise a NULL left value or a NULL candidate is
    unknown, and anything else is false."""
    if not candidates:
        return "false"
    if value != "null" and any(value == item for item in candidates):
        return "true"
    if value == "null" or any(item == "null" for item in candidates):
        return "null"
    return "false"


def membership_truth_rows(target):
    """Explicit three-valued `[not] in` table over the chain rows' flags."""

    def flag(name):
        return _bool(target, None if name == "null" else name == "true")

    rows = []
    for value in MEMBERSHIP_FLAGS:
        row = []
        for label in emission.MEMBERSHIP_TRUTH_LABELS:
            result = _membership(value, MEMBERSHIP_CANDIDATES[label.split("_", 1)[1]])
            row.append(flag(result if label.startswith("in_") else NOT_TABLE[result]))
        rows.append(row)
    return rows


def _decimal(value: str) -> dict[str, str]:
    return {"kind": "decimal", "value": value}


def _maybe(value):
    return dict(NULL) if value is None else _integer(str(value))


# Every aggregate oracle below is stated from the authored fixture rows and the
# published function rules, never from an observation. A count is a non-null
# occurrence count; an extreme value over an empty or all-null input is NULL.
AGGREGATE_EXPECTED = {
    ("X_aggregate_global", "bag"): ((3, 2, 1, 1, 1),),
    ("X_aggregate_global", "empty"): ((0, 0, 0, None, None),),
    ("X_aggregate_global", "all_null"): ((2, 0, 0, None, None),),
    # A pre-input filter that keeps no row still leaves the one GLOBAL row.
    ("X_aggregate_global", "where_false"): ((0, 0, 0, None, None),),
    # Hidden determinants: four distinct groups, two identical visible rows.
    ("X_aggregate_grouped", "hidden"): ((2, 1), (1, 1), (1, 0), (1, 1)),
    ("X_aggregate_grouped", "empty"): (),
    ("Y_aggregate_constant", "grouped"): ((1, 5),),
    ("Y_aggregate_constant", "empty"): (),
    # key [1, 1, 2, NULL, 3] gives bucket [0, 0, 1, 0, 1] (UNKNOWN takes ELSE) and
    # value [10, NULL, 20, NULL, 30] gives weight [1, 1, 2, 1, 2].
    ("Y_aggregate_computed", "let_key"): ((0, 3, 1), (1, 2, 2)),
    ("Y_aggregate_computed", "bind"): ((0, 3, 1), (1, 2, 2)),
    ("Y_aggregate_satisfying", "retained"): ((2, 1, 20), (3, 1, 30)),
    ("Y_aggregate_satisfying", "bind"): ((2, 1, 20), (3, 1, 30)),
    ("Y_aggregate_satisfying", "before_input"): ((1, 1, 10), (2, 1, 20), (3, 1, 30)),
    ("Y_aggregate_satisfying", "let_reference"): ((1, 1), (2, 1), (3, 1)),
    ("Z_aggregate_composition", "named"): ((1, 2), (2, 1), (None, 1), (3, 1)),
    ("Z_aggregate_composition", "imported"): ((1, 2), (2, 1), (None, 1), (3, 1)),
    ("Z_aggregate_composition", "let_where"): ((1, 2, 1), (2, 1, 1), (3, 1, 1)),
    ("Z_aggregate_composition", "downstream_filter"): ((1, 2),),
    ("Z_aggregate_composition", "computed"): (
        (1, 1, 1, 0, 10, 13),
        (2, 1, 0, 0, 20, 23),
        (3, 1, 0, 0, 30, 33),
        (None, 1, 1, None, 0, None),
    ),
    ("Z_aggregate_joined", "inner_fanout"): ((1, 4), (2, 1), (3, 1)),
    ("Z_aggregate_joined", "left_nullable"): (
        (10, 1, 1),
        (11, 1, 0),
        (98, 1, 0),
        (99, 1, 0),
    ),
    ("Z_aggregate_joined", "right_accumulated"): ((1, 2), (2, 1), (None, 1), (3, 1)),
    ("Z_aggregate_joined", "full_restricted"): ((1, 2), (2, 1), (3, 1), (None, 3)),
    ("Z_aggregate_membership", "semi_global"): ((0,),),
    ("Z_aggregate_membership", "anti_global"): ((1,), (1,), (None,)),
    ("Z_aggregate_membership", "semi_grouped"): (),
    ("Z_aggregate_membership", "anti_grouped"): ((0,), (1,), (1,), (None,)),
    ("Z_aggregate_membership", "filtered_global"): (),
    # The retained groups are {2, NULL, 3}; a base-source scan would instead
    # match the two left `1` occurrences, so this membership is not that.
    ("Z_aggregate_membership", "satisfying_right"): (),
    ("Z_aggregate_transport", "outer_null"): (
        (0, None),
        (1, 2),
        (1, 2),
        (None, None),
    ),
}
AGGREGATE_TYPE_CODES = {
    "postgres": {"Int": 20, "Bool": 16, "Text": 25, "Decimal": 1700, "Float": 701},
    "mysql": {"Int": 8, "Bool": 1, "Text": 253, "Decimal": 246, "Float": 5},
}


def aggregate_rows(target, case, variant):
    """The exact typed BAG one aggregate case must observe on this target."""
    if (case, variant) == ("V_aggregate_blocked", "sum_direct"):
        # PostgreSQL only (Q1): 10 + 20 + 30, the two NULL values adding
        # nothing, accumulated exactly and narrowed to bigint.
        return [[_integer("60")]]
    if (case, variant) == ("V_aggregate_blocked", "sum_hidden_right"):
        # The keys 0, 1, 1 and NULL never equal the global sum 60.
        return []
    if (case, variant) == ("V_aggregate_blocked", "avg_direct"):
        # The qualified `value` carrier contributes 10, 20 and 30; AVG's
        # selected target cast publishes their exact binary64 mean.
        return [[_float(20.0)]]
    if (case, variant) == ("V_aggregate_blocked", "stddev_direct"):
        # PostgreSQL only: the sample deviation of 10, 20 and 30 is exactly 10,
        # so the receipt comparator stays exact.
        return [[_float(10.0)]]
    if (case, variant) == ("V_aggregate_blocked", "stddev_float"):
        # Five equal 1.5 values deviate by exactly 0.0.
        return [[_float(0.0)]]
    if (case, variant) == ("V_aggregate_blocked", "spread_direct"):
        # PostgreSQL only: rid 10 to 14 have the sample variance 2.5 and the
        # population variance 2.0 exactly, and the population deviation is the
        # binary64 square root of 2.0.
        return [[_float(2.5), _float(2.0), _float(1.4142135623730951)]]
    if (case, variant) == ("V_aggregate_blocked", "spread_float"):
        # Five equal 1.5 values vary by exactly 0.0.
        return [[_float(0.0), _float(0.0), _float(0.0)]]
    if (case, variant) == ("V_aggregate_blocked", "sum_float"):
        # Five 1.5 values sum exactly to 7.5 in binary64.
        return [[_float(7.5)]]
    if (case, variant) == ("V_aggregate_blocked", "avg_float"):
        return [[_float(1.5)]]
    if (case, variant) == ("V_aggregate_blocked", "postgres_carriers"):
        # Both targets: five labels, four distinct under C or
        # utf8mb4_0900_bin, NO PAD ("a", "A", "a " and the emoji), two
        # distinct flags, the least amount -0.01 and the greatest ratio 1.5.
        return [
            [
                _integer("5"),
                _integer("4"),
                _integer("2"),
                _decimal("-0.01"),
                _float(1.5),
            ]
        ]
    if (case, variant) == ("V_aggregate_blocked", "count_distinct_tuple"):
        # PostgreSQL only: (label, flag) skips the two None flags, leaving
        # ("a", true) twice and ("A", false); (amount, ratio) holds 1.00, 2.00
        # and -0.01 beside 1.5; (key, value) skips the rows with a None, leaving
        # (1, 10), (2, 20) and (3, 30); (label, amount, rid) has five rows.
        return [[_integer("2"), _integer("3"), _integer("3"), _integer("5")]]
    if (case, variant) == ("V_aggregate_blocked", "inline_arguments"):
        # (10 + 20 + 30) * 2, three non-NULL value + 1 and
        # their mean (11 + 21 + 31) / 3.
        return [[_integer("120"), _integer("3"), _float(21.0)]]
    if (case, variant) == ("X_aggregate_grouped", "visible"):
        return [
            [_bool(target, flag), _maybe(key), _maybe(key), _integer(str(total))]
            for flag, key, total in (
                (True, 1, 2),
                (False, 2, 1),
                (None, None, 1),
                (None, 3, 1),
            )
        ]
    if (case, variant) == ("Y_aggregate_computed", "join_key"):
        # key [1, 1, 2, NULL, 3] by rid 10..14 joins (10,10) (10,11) (11,10)
        # (11,11) (12,12) (14,14); `agg.rid > r.rid or r.rid > 12` holds only for
        # (11,10) and (14,14), and the NULL key matches nothing. MIN/MAX read the
        # right rid: 10..12 for FALSE and 10..14 for TRUE (the left side's 11
        # would show a wrong-side read).
        return [
            [_bool(target, flag), *(_integer(str(n)) for n in (total, low, top))]
            for flag, total, low, top in ((False, 4, 10, 12), (True, 2, 10, 14))
        ]
    if case == "Y_aggregate_domains":
        if variant == "bool_key":
            return [
                [_bool(target, flag), _integer(str(total))]
                for flag, total in ((True, 2), (False, 1), (None, 2))
            ]
        if variant == "text_key":
            return [
                [_text(label), _integer(str(total))]
                for label, total in (("a", 2), ("A", 1), ("a ", 1), ("😀", 1))
            ]
        return [
            [_decimal(amount), _integer(str(total))]
            for amount, total in (("1.00", 3), ("2.00", 1), ("-0.01", 1))
        ]
    if (case, variant) == ("Z_aggregate_composition", "source_keys"):
        return [
            [_integer(key), _text(label), _integer(str(total))]
            for key, label, total in (
                ("9007199254740993", "trail 😀  ", 2),
                ("0", "A", 1),
                ("1", "a ", 1),
            )
        ]
    return [
        [_maybe(value) for value in row] for row in AGGREGATE_EXPECTED[case, variant]
    ]


def aggregate_types(target, case, variant):
    codes = AGGREGATE_TYPE_CODES[target]
    logical = emission.aggregate_labels(emission.AGGREGATE_LOGICAL, case, variant)
    types = [codes[tag] for tag in logical]
    if (target, case, variant) == ("mysql", "Y_aggregate_computed", "join_key"):
        # The `later` key is a computed comparison, not a TINYINT Bool field;
        # MySQL's GROUP BY materializes its display width 1 as INT (LONG).
        types[0] = 3
    return types


def parameter_records(document, bindings=None):
    """The submitted native values as receipt records; a v2 header parameter
    takes the caller's binding by name (None is a typed NULL)."""
    records = []
    header = document.get("parameters", [])
    for use in document["parameter_uses"]:
        if use["server_index"] <= len(records):
            continue
        owner = use.get("owner", {"kind": "slot", "slot": use.get("slot")})
        if owner["kind"] == "parameter":
            assert bindings is not None
            parameter = header[owner["parameter"]]
            tag, payload = parameter["tag"], bindings[parameter["name"]]
            if payload is None:
                records.append({"kind": "null"})
                continue
            if tag in {"Int", "Float"}:
                payload = str(payload) if tag == "Int" else payload.hex()
            elif (
                tag
                in emission_parameters.PARAMETER_PHYSICAL[document["target"]["family"]]
            ):
                tag, payload = "Text", emission_parameters.parameter_text(tag, payload)
        else:
            value = document["fixed_values"][owner["slot"]]
            tag, payload = value["tag"], value["value"]
        if tag == "Bool" and document["target"]["family"] == "mysql":
            record = {"kind": "int", "value": "1" if payload else "0"}
        else:
            record = {
                "kind": {
                    "Bool": "bool",
                    "Int": "int",
                    "Float": "float",
                    "Text": "text",
                }[tag],
                "value": payload,
            }
        records.append(record)
    return records


def parameter_expectation(target, variant):
    """(rows, labels, physical types) of one Q_query_parameters binding.

    The native relation holds (id 11, plain 7) twice; `where id > low and
    plain != 3` keeps both for low 10 and -5, `echo` is the bound label (a typed
    NULL when unbound to a value) and `above` is low + 1. Stated by hand from
    the bindings, never read back from SQL. A position variant takes its
    PARAMETER_POSITION_EXPECTED rows."""
    if variant in emission.PARAMETER_POSITION_VARIANTS:
        columns = PARAMETER_POSITION_COLUMNS[
            emission.PARAMETER_POSITION_VARIANTS[variant]
        ]
        codes = AGGREGATE_TYPE_CODES[target]
        return (
            PARAMETER_POSITION_EXPECTED[variant],
            tuple(label for label, _ in columns),
            [codes[tag] for _, tag in columns],
        )
    if variant in emission.TYPED_PARAMETER_BODIES:
        # typed_timestamp keeps the one 1970-01-01 row at 0.00 (id 0): the
        # 1969 rows are before `since`, the -0.01 row is below `floor`;
        # typed_uuid keeps both rows of the bound UUID (id BIG).
        bigint = 20 if target == "postgres" else 8
        ids = ("0",) if variant == "typed_timestamp" else (str(BIG), str(BIG))
        return [[_integer(i)] for i in ids], ("id",), [bigint]
    values = emission.bindings("Q_query_parameters", variant)
    assert values is not None
    label = values["label"]
    row = [
        _integer("11"),
        {"kind": "null"} if label is None else _text(label),
        _integer(str(values["low"] + 1)),
    ]
    bigint = 20 if target == "postgres" else 8
    text = 25 if target == "postgres" else 253
    return [row, row], ("id", "echo", "above"), [bigint, text, bigint]


def fixed_metadata(target, *, named):
    tags = emission.FIXED_NAMED_TAGS if named else emission.FIXED_TAGS
    # Every Text anchor result, empty or not and whichever literal policy
    # produced it, is VAR_STRING on the pinned MySQL 8.4.13; the CAST target
    # spelling is not the protocol result type.
    mapping = (
        {"Bool": 16, "Int": 20, "Float": 701, "Text": 25}
        if target == "postgres"
        else {"Bool": 8, "Int": 8, "Float": 5, "Text": 253}
    )
    return [mapping[tag] for tag in tags]


# Slice10 result-boundary oracles, stated by hand from the four published
# emission rows (id = BIG, BIG, 0, 1; flag = true, true, false, NULL; text =
# "trail 😀  " x2, "A", "a "), the dupes relation and the published rules. An
# ordered oracle is a list in the exact required order; an unordered one is a
# BAG. Nothing here is read back from an observation.
RESULT_MIGRATED = {
    ("O_named_later", "order_ordinary"),
    ("O_named_later", "order_rebound"),
    ("O_named_later", "order_completed"),
}


def _int_type(target):
    return 20 if target == "postgres" else 8


def metamorphic_expectation(target, variant):
    """(rows, labels, physical types) of one Slice15 premise, derived by hand.

    phase66_rows holds ids 1, 1: `rows.id > r.id` never holds, so every LEFT row
    null-extends `r` and the RIGHT match on that NULL keeps each `last` row alone.
    The native table holds (id 11, neighbor NULL) twice: both UNION forms keep
    only the two id rows.
    """
    if variant == "join_chain_accumulated":
        return [[NULL, _integer("1")]] * 2, ("a", "b"), [_int_type(target)] * 2
    return [[_integer("11")]] * 2, ("k",), [_int_type(target)]


def result_expectation(target, case, variant):
    """(rows, labels, physical types, logical tags, ordered) for one result case."""
    big, zero, one = _integer(BIG_TEXT), _integer("0"), _integer("1")
    i = _int_type(target)
    if (case, variant) == ("O_named_later", "order_ordinary"):
        return [[zero], [one], [big], [big]], ["Key"], [i], ["Int"], True
    if (case, variant) == ("V_result_blocked", "order_expression"):
        # id + 1 fits even for BIG_TEXT. Return the original id, including ties.
        return [[zero], [one], [big], [big]], ["record_id"], [i], ["Int"], True
    if (case, variant) == ("O_named_later", "order_rebound"):
        # The upstream keeps row_number <= 3 and w <= 2: ids 0 and 1; LIMIT 1
        # after ORDER BY id keeps 0.
        return [[zero]], ["id"], [i], ["Int"], True
    if (case, variant) == ("O_named_later", "order_completed"):
        # 4 x 4 CROSS JOIN rows, ordered by the left id.
        return (
            [[zero]] * 4 + [[one]] * 4 + [[big]] * 8,
            ["id"],
            [i],
            ["Int"],
            True,
        )
    if case == "O_result_distinct":
        if variant == "visible_int":
            return [[big], [zero], [one]], ["record_id"], [i], ["Int"], False
        if variant == "null_duplicates":
            return [[one], [dict(NULL)]], ["v"], [i], ["Int"], False
        # Groups BIG -> 2, 0 -> 1, 1 -> 1; the hidden key never enters the tuple.
        return [[_integer("2")], [one]], ["total"], [i], ["Int"], False
    if case == "O_result_order":
        if variant == "ordinary_desc":
            return [[big], [big], [one], [zero]], ["record_id"], [i], ["Int"], True
        if variant == "nullable_key":
            # Each target's own native NULL posture for an ascending key:
            # PostgreSQL sorts NULL last, MySQL sorts NULL first.
            true, false = _bool(target, True), _bool(target, False)
            body = [[zero, false], [big, true], [big, true]]
            null_row = [one, dict(NULL)]
            rows = body + [null_row] if target == "postgres" else [null_row] + body
            bool_type = 16 if target == "postgres" else 1
            return rows, ["record_id", "active"], [i, bool_type], ["Int", "Bool"], True
        if variant == "constant_key":
            return [[big], [big], [one], [zero]], ["record_id"], [i], ["Int"], True
        # helper_hidden: binary collation orders "A" < "a " < "trail 😀  ".
        return [[zero], [one], [big], [big]], ["record_id"], [i], ["Int"], True
    if case == "O_result_limit":
        if variant == "positive":
            return [[zero], [one]], ["record_id"], [i], ["Int"], True
        if variant == "zero":
            return [], ["record_id"], [i], ["Int"], True
        if variant == "inner_then_filter":
            # LIMIT 1 after ORDER BY id keeps 0; the outer filter id > 0 drops it.
            return [], ["rid"], [i], ["Int"], True
        # filter_then_limit: id > 0 first, then ORDER BY id LIMIT 1 keeps 1.
        return [[one]], ["rid"], [i], ["Int"], True
    if case == "O_result_sharing":
        # One producer ORDER BY id LIMIT 2 = {0, 1}; the self join pairs them.
        return [[zero, zero], [one, one]], ["a", "b"], [i, i], ["Int", "Int"], False
    if case == "O_result_membership":
        kind, right = variant.split("_", 1)
        if right == "limit0":
            rows = [] if kind == "semi" else [[big], [big], [zero], [one]]
        else:
            rows = [[zero]] if kind == "semi" else [[big], [big], [one]]
        return rows, ["a"], [i], ["Int"], False
    assert case == "O_result_window"
    if variant == "qualify_distinct":
        return [[big], [zero], [one]], ["record_id"], [i], ["Int"], False
    if variant == "selected_order":
        # row_number over id: 0 -> 1, 1 -> 2, BIG -> 3 and 4; DESC LIMIT 2.
        return (
            [[big, _integer("4")], [big, _integer("3")]],
            ["record_id", "n"],
            [i, i],
            ["Int", "Int"],
            True,
        )
    # qualify_order_limit: rows 0, 1, BIG survive; DISTINCT; ORDER BY id DESC LIMIT 2.
    return [[big], [one]], ["record_id"], [i], ["Int"], True


# Slice11 SET oracles, stated by hand from the fixture rows and the published
# multiplicity laws (UNION ALL m+n, UNION DISTINCT 1, INTERSECT ALL min, INTERSECT
# DISTINCT 1 iff both, EXCEPT ALL max(m-n,0), EXCEPT DISTINCT 1 iff right absent).
# Nothing here is read back from an observation.
SET_MIGRATED = {("O_named_later", "union_dag"), ("O_named_later", "two_facades")}


def _set_chain_rows(target, copies):
    """The `first` producer's seven columns, `copies` times, as a BAG."""
    rows = []
    for row in emission_rows(target):
        text, ident, flag, money, ratio = row
        rows.append([text, ident, money, flag, money, ratio, text])
    return rows * copies


def set_expectation(target, case, variant):
    """(rows, labels, physical types, logical tags, ordered) for one SET case."""
    i = _int_type(target)
    big, zero, one, two = (
        _integer(BIG_TEXT),
        _integer("0"),
        _integer("1"),
        _integer("2"),
    )
    null = dict(NULL)
    text_type = 25 if target == "postgres" else 253
    if (case, variant) in SET_MIGRATED:
        chain_types = (
            [25, 20, 1700, 16, 1700, 701, 25]
            if target == "postgres"
            else [253, 8, 246, 1, 246, 5, 253]
        )
        labels = [
            "TextValue",
            "Key",
            "key",
            "FlagValue",
            "AmountValue",
            "RatioValue",
            "omitted",
        ]
        logical = ["Text", "Int", "Decimal", "Bool", "Decimal", "Float", "Text"]
        if variant == "two_facades":
            return _set_chain_rows(target, 2), labels, chain_types, logical, False
        # union_dag: three self UNION ALL levels over `first`, then Key alone.
        return (
            [[row[1]] for row in _set_chain_rows(target, 8)],
            ["Key"],
            [i],
            ["Int"],
            False,
        )
    if case == "S_set_forms":
        rows = {
            "union_all": [[one]] * 3 + [[null]] * 3,
            "union_distinct": [[one], [null]],
            "intersect_all": [[one], [null]],
            "intersect_distinct": [[one], [null]],
            "except_all": [[one]],
            "except_distinct": [],
        }[variant]
        return rows, ["k"], [i], ["Int"], False
    if case == "S_set_multiplicity":
        rows = {
            "intersect_all": [[one], [one], [null], [null]],
            "intersect_distinct": [[one], [null]],
            "empty_left": [],
            "empty_right": [[one], [one], [null]],
        }[variant]
        label = "v" if variant.startswith("intersect") else "k"
        return rows, [label], [i], ["Int"], False
    if case == "S_set_positions":
        a, b, c = _text("a"), _text("b"), _text("c")
        if variant == "two_column_intersect_distinct":
            rows = [[null, c]]
        elif variant == "two_column_except_all":
            rows = [[one, a], [two, b]]
        else:
            rows = [[one, a], [one, b], [null, c], [one, b], [null, a], [null, c]]
        labels = ["k", "t"] if variant == "renamed_labels_union_all" else ["v", "t"]
        return rows, labels, [i, text_type], ["Int", "Text"], False
    if case == "S_set_domains":
        if variant in {"timestamp_union_all", "timestamp_union_distinct"}:
            before = {"kind": "datetime", "value": "1969-12-31T23:59:59.999999"}
            after = {"kind": "datetime", "value": "1970-01-01T00:00:00.000001"}
            values = (
                [[before]] * 4 + [[dict(NULL)]] * 2 + [[after]] * 2
                if variant.endswith("_all")
                else [[before], [dict(NULL)], [after]]
            )
            return (
                values,
                ["t"],
                [1114 if target == "postgres" else 12],
                ["Timestamp"],
                False,
            )
        if variant == "text_union_distinct":
            rows = [[_text("trail 😀  ")], [_text("A")], [_text("a ")]]
            return rows, ["t"], [text_type], ["Text"], False
        if variant == "decimal_intersect_all":
            rows = [[_decimal("12.30")], [_decimal("12.30")], [_decimal("-0.01")]]
            return (
                rows,
                ["m"],
                [1700 if target == "postgres" else 246],
                ["Decimal"],
                False,
            )
        if variant == "big_int_except_all":
            return [[zero], [one]], ["k"], [i], ["Int"], False
        if variant.startswith("nullable_"):
            # nulls.key = [NULL, NULL] and rows.id = [BIG, BIG, 0, 1].
            rows = [] if variant.endswith("intersect") else [[big], [zero], [one]]
            return rows, ["k"], [i], ["Int"], False
        if variant == "bool_union_distinct":
            rows = [[_bool(target, True)], [_bool(target, False)], [null]]
            return rows, ["f"], [16 if target == "postgres" else 1], ["Bool"], False
        rows = [[_float(-0.0)]] * 4 + [[_float(1.5)]] * 2 + [[_float(0.0)]] * 2
        return rows, ["r"], [701 if target == "postgres" else 5], ["Float"], False
    if case == "S_set_nesting":
        rows = {
            "left_fold_except": [],
            "right_nested_except": [[one]],
            "mixed_union_except": [[one]],
        }[variant]
        return rows, ["k"], [i], ["Int"], False
    if case == "S_set_boundaries":
        if variant == "ordered_operands":
            return [[zero], [zero], [one], [one]], ["k"], [i], ["Int"], False
        if variant == "limit_zero_operand":
            return [[big], [big], [zero], [one]], ["k"], [i], ["Int"], False
        if variant == "except_read_twice":
            return [[zero], [zero]], ["k"], [i], ["Int"], False
        if variant == "one_row_left_join":
            rows = [[big, null], [big, null], [zero, null], [one, one]]
            return rows, ["a", "k"], [i, i], ["Int", "Int"], False
        if variant == "distinct_operand":
            return (
                [[big], [big], [zero], [zero], [one], [one]],
                ["k"],
                [i],
                ["Int"],
                False,
            )
        # outer_consumer: u = [BIG, BIG, 0, 1, BIG, BIG, 1]; k > 0; ORDER BY k LIMIT 1.
        return [[one]], ["k"], [i], ["Int"], True
    if case == "S_set_producers":
        if variant == "grouped_union":
            rows = [[big, two], [zero, one], [one, one]] * 2
            return rows, ["k", "total"], [i, i], ["Int", "Int"], False
        if variant == "global_empty_union":
            return [[zero], [zero]], ["c"], [i], ["Int"], False
        if variant == "satisfying_union":
            return (
                [[big, two], [big, two]],
                ["k", "total"],
                [i, i],
                ["Int", "Int"],
                False,
            )
        if variant == "window_union_distinct":
            return [[zero], [one]], ["k"], [i], ["Int"], False
        # set_to_window: row_number over k of [BIG, BIG, 0, 1, BIG, BIG, 1].
        rows = [[zero, one], [one, two], [one, _integer("3")]] + [
            [big, _integer(str(n))] for n in (4, 5, 6, 7)
        ]
        return rows, ["k", "n"], [i, i], ["Int", "Int"], False
    if case == "S_set_membership":
        rows = {
            "semi_except": [[two]],
            "anti_except": [[one], [one], [null]],
            "semi_intersect": [[one], [one]],
            "anti_intersect": [[two], [null]],
        }[variant]
        return rows, ["a"], [i], ["Int"], False
    assert case == "S_set_literals"
    rows = [[big, one]] * 4 + [[zero, one]] * 2 + [[one, one]] * 2
    return rows, ["k", "m"], [i, i], ["Int", "Int"], False


def check_set_case(observation, document, target, case_id, variant):
    rows, labels, physical, logical, ordered = set_expectation(target, case_id, variant)
    actual = observation["rows"]
    if ordered:
        if actual != rows:
            raise ValueError("SET ordered row mismatch")
    elif Counter(json.dumps(row, sort_keys=True) for row in actual) != Counter(
        json.dumps(row, sort_keys=True) for row in rows
    ):
        raise ValueError("SET typed BAG mismatch")
    metadata = observation["metadata"]
    if [m[0] for m in metadata] != labels or [m[1] for m in metadata] != physical:
        raise ValueError("SET positional physical metadata mismatch")
    if [c["label"] for c in document["columns"]] != labels or [
        c["logical_type"]["name"] for c in document["columns"]
    ] != logical:
        raise ValueError("SET positional logical metadata mismatch")


def check_result_case(observation, document, target, case_id, variant):
    rows, labels, physical, logical, ordered = result_expectation(
        target, case_id, variant
    )
    actual = observation["rows"]
    if ordered:
        if actual != rows:
            raise ValueError("result boundary ordered row mismatch")
    elif Counter(json.dumps(row, sort_keys=True) for row in actual) != Counter(
        json.dumps(row, sort_keys=True) for row in rows
    ):
        raise ValueError("result boundary typed BAG mismatch")
    metadata = observation["metadata"]
    if [m[0] for m in metadata] != labels or [m[1] for m in metadata] != physical:
        raise ValueError("result boundary positional physical metadata mismatch")
    if [c["label"] for c in document["columns"]] != labels or [
        c["logical_type"]["name"] for c in document["columns"]
    ] != logical:
        raise ValueError("result boundary positional logical metadata mismatch")


# Phase72 Lane E (B10): the independent merged-class oracle. It evaluates each
# F_float_values program over the literal seed tuples with Python float `==`
# and `<` (filters, joins, comparisons) and Counter classes (merges), never the
# emitter. Transport rows are bit-exact (P3); a merged zero may show any sign
# that some member of its class has, and a one-sign class must show that sign
# (P2, F4); ORDER is a sequence of tie groups with free order inside each and a
# LIMIT cut may take any part of its boundary group (P4).
FLOAT_ROWS = ((BIG, -0.0), (BIG, -0.0), (0, 1.5), (1, 0.0))
FLOAT_SA = tuple(row[5] for row in AGGREGATE_TABLE_ROWS["phase66 set left é"])
FLOAT_SB = tuple(row[5] for row in AGGREGATE_TABLE_ROWS["phase66 set right é"])
FLOAT_AGG = tuple(row[5] for row in AGGREGATE_TABLE_ROWS["phase66 agg é"])
FLOAT_PHYSICAL = {
    "postgres": {"Int": 20, "Float": 701, "Bool": 16},
    "mysql": {"Int": 8, "Float": 5, "Bool": 8},
}


class FloatWithin:
    """A projected window quotient: finite, inside (low, high], never its bits."""

    def __init__(self, low: float, high: float) -> None:
        self.low, self.high = low, high

    def admits(self, value: Any) -> bool:
        return type(value) is float and self.low < value <= self.high


def _float_class(value: Any) -> Any:
    """F2's class of one cell: -0.0 and 0.0 are one value; NULL is its own."""
    return 0.0 if type(value) is float and value == 0 else value


def _signs(values) -> frozenset[str]:
    return frozenset("-" if math.copysign(1.0, v) < 0 else "+" for v in values)


def _merged(rows, members):
    """Merged rows over class representatives, with each zero class's member
    signs taken across every input of the merging operation."""
    return ("merged", tuple(rows), _signs(v for v in members if v == 0))


def _percent_rank(ids, value):
    below = sum(other < value for other in ids)
    return below / (len(ids) - 1)


def _cume_dist(ids, value):
    return sum(other <= value for other in ids) / len(ids)


def _float_expected() -> dict[tuple[str, str], tuple[Any, ...]]:
    rows, sa, sb = FLOAT_ROWS, FLOAT_SA, FLOAT_SB
    ratios = tuple(r for _, r in rows)
    ids = tuple(i for i, _ in rows)
    zeros = tuple(v for v in sb if v < 1.0)
    negatives = tuple(r for i, r in rows if i > 1)
    case = emission.FLOAT_CASE
    select, ratio = ("record_id", "r"), ("Int", "Float")

    def bag(*filtered):
        return ("bag", tuple(filtered))

    def where(predicate):
        return bag(*((i, r) for i, r in rows if predicate(r)))

    def counted(values):
        counts = Counter(_float_class(v) for v in values)
        return [(value, n) for value, n in counts.items()]

    def bag_minus(left, right):
        remaining = Counter(_float_class(v) for v in left)
        remaining.subtract(_float_class(v) for v in right)
        return [value for value, n in remaining.items() for _ in range(max(n, 0))]

    def bag_meet(left, right):
        common = Counter(_float_class(v) for v in left) & Counter(
            _float_class(v) for v in right
        )
        return list(common.elements())

    def classes(*values):
        return list(dict.fromkeys(_float_class(v) for v in values))

    def ordered(reverse, limit=None):
        keyed = sorted(rows, key=lambda item: item[1], reverse=reverse)
        groups: list[list[tuple[int, float]]] = []
        for item in keyed:
            if groups and groups[-1][0][1] == item[1]:
                groups[-1].append(item)
            else:
                groups.append([item])
        return ("ordered", tuple(map(tuple, groups)), limit)

    expected: dict[tuple[str, str], tuple[Any, ...]] = {
        (case, "fc_where"): (
            select,
            ratio,
            where(lambda r: r == 0.0 and r == -0.0 and 0.0 <= r <= 0.0),
        ),
        (case, "fc_rows"): (
            (
                *select,
                "eq",
                "eq_negative",
                "ne",
                "lt",
                "le",
                "gt",
                "ge",
                "listed",
                "unlisted",
                "member",
                "outsider",
                "unless_zero",
                "unless_negative_zero",
                "widened",
                "widened_big",
            ),
            (*ratio, *("Bool",) * 11, "Float", "Float", "Float", "Bool"),
            bag(
                *(
                    (
                        i,
                        r,
                        r == 0.0,
                        r == -0.0,
                        r != 0.0,
                        r < 0.0,
                        r <= -0.0,
                        r > -0.0,
                        r >= 0.0,
                        any(r == v for v in (-0.0,)),
                        not any(r == v for v in (-0.0,)),
                        any(r == n for n in negatives),
                        not any(r == n for n in negatives),
                        None if r == 0.0 else r,
                        None if r == -0.0 else r,
                        float(i),
                        float(i) == 9007199254740992.0,
                    )
                    for i, r in rows
                )
            ),
        ),
        (case, "fp_zeros"): (select, ratio, where(lambda r: r == -0.0 and r == 0.0)),
        # percent_rank 2/3 is a quotient: compared only against its threshold.
        (case, "fw_windows"): (
            ("record_id", "p", "c"),
            ("Int", "Float", "Float"),
            bag(
                *(
                    (
                        i,
                        _percent_rank(ids, i)
                        if _percent_rank(ids, i) in (0.0, 1.0)
                        else FloatWithin(0.5, 1.0),
                        _cume_dist(ids, i),
                    )
                    for i in ids
                    if _percent_rank(ids, i) > 0.5 or _cume_dist(ids, i) <= 0.25
                )
            ),
        ),
        (case, "fh_average"): (
            ("record_id", "a"),
            ("Int", "Float"),
            bag(*((i, float(i)) for i in dict.fromkeys(ids) if float(i) < 2.0)),
        ),
        (case, "fh_key"): (
            ("ratio", "n"),
            ("Float", "Int"),
            _merged(
                [(v, n) for v, n in counted(ratios) if v == 0.0],
                ratios,
            ),
        ),
        (case, "fj_inner"): (
            ("left_ratio", "right_ratio"),
            ("Float", "Float"),
            bag(*((left, right) for left in sa for right in sb if left == right)),
        ),
        (case, "fj_left"): (
            ("left_ratio", "right_ratio"),
            ("Float", "Float"),
            bag(
                *(
                    pair
                    for left in sa
                    for pair in (
                        [(left, z) for z in zeros if z == left] or [(left, None)]
                    )
                )
            ),
        ),
        (case, "fx_any"): (
            ("r",),
            ("Float",),
            bag(*((v,) for v in sa if any(z == v for z in zeros))),
        ),
        (case, "fx_not_any"): (
            ("r",),
            ("Float",),
            bag(*((v,) for v in sa if not any(z == v for z in zeros))),
        ),
        (case, "fo_ascending"): (("record_id", "ratio"), ratio, ordered(False)),
        (case, "fo_descending"): (("record_id", "ratio"), ratio, ordered(True)),
        (case, "fo_limit"): (("record_id", "ratio"), ratio, ordered(False, 2)),
        (case, "fd_rows"): (
            ("r",),
            ("Float",),
            _merged([(v,) for v in classes(*ratios)], ratios),
        ),
        (case, "fd_negative"): (
            ("r",),
            ("Float",),
            _merged([(v,) for v in classes(*negatives)], negatives),
        ),
        (case, "fd_positive"): (
            ("r",),
            ("Float",),
            _merged([(v,) for v in classes(*zeros)], zeros),
        ),
        **{
            (case, name): (
                ("r",),
                ("Float",),
                _merged([(v,) for v in classes(*sa, *sb)], (*sa, *sb)),
            )
            for name in ("fu_left_right",)
        },
        (case, "fu_negative"): (
            ("r",),
            ("Float",),
            _merged([(v,) for v in classes(*negatives)], negatives),
        ),
        (case, "fi_distinct"): (
            ("r",),
            ("Float",),
            _merged([(v,) for v in dict.fromkeys(bag_meet(sa, sb))], (*sa, *sb)),
        ),
        (case, "fi_all"): (
            ("r",),
            ("Float",),
            _merged([(v,) for v in bag_meet(sa, sb)], (*sa, *sb)),
        ),
        (case, "fi_negative"): (
            ("r",),
            ("Float",),
            _merged([(v,) for v in classes(*negatives)], negatives),
        ),
        (case, "fe_distinct"): (
            ("r",),
            ("Float",),
            _merged(
                [(v,) for v in classes(*sa) if v not in map(_float_class, sb)],
                (*sa, *sb),
            ),
        ),
        (case, "fe_all"): (
            ("r",),
            ("Float",),
            _merged([(v,) for v in bag_minus(sa, sb)], (*sa, *sb)),
        ),
        (case, "fe_rows_all"): (
            ("r",),
            ("Float",),
            _merged([(v,) for v in bag_minus(ratios, sa)], (*ratios, *sa)),
        ),
        (case, "fv_distinct"): (
            ("r",),
            ("Float",),
            _merged([(v,) for v in classes(0.0, -0.0)], (0.0, -0.0)),
        ),
        (case, "fv_union"): (
            ("r",),
            ("Float",),
            _merged([(v,) for v in classes(-0.0, 0.0)], (-0.0, 0.0)),
        ),
        (case, "fg_ratio"): (
            ("ratio", "n"),
            ("Float", "Int"),
            _merged(counted(ratios), ratios),
        ),
        (case, "fg_signed_let"): (
            ("k", "n"),
            ("Float", "Int"),
            _merged(
                counted(-0.0 if i > 1 else 0.0 for i in ids),
                tuple(-0.0 if i > 1 else 0.0 for i in ids),
            ),
        ),
        (case, "fg_widened"): (
            ("k", "n"),
            ("Float", "Int"),
            _merged(counted(float(i) for i in ids), tuple(float(i) for i in ids)),
        ),
        # The Float witnesses that now emit on PostgreSQL.
        ("V_row_blocked", "float_comparison"): (
            ("same",),
            ("Bool",),
            bag(*((r == r,) for r in ratios)),
        ),
        # E4: binary64 doubling keeps each zero's sign (-0.0 + -0.0 is -0.0).
        ("V_row_blocked", "float_arithmetic"): (
            ("total",),
            ("Float",),
            bag(*((r + r,) for r in ratios)),
        ),
        ("V_aggregate_blocked", "float_key"): (
            ("r", "total"),
            ("Float", "Int"),
            _merged(counted(FLOAT_AGG), FLOAT_AGG),
        ),
        ("V_result_blocked", "float_distinct"): (
            ("r",),
            ("Float",),
            _merged([(v,) for v in classes(*ratios)], ratios),
        ),
        ("V_set_blocked", "float_intersect_all"): (
            ("r",),
            ("Float",),
            _merged([(v,) for v in bag_meet(ratios, ratios)], ratios),
        ),
    }
    return expected


FLOAT_EXPECTED = _float_expected()


def _float_value(cell: Any, logical: str) -> Any:
    """One receipt cell as the Python value the oracle compares."""
    check_cell(cell, array=False)
    kind = cell["kind"]
    if kind == "null":
        return None
    if logical == "Float" and kind == "float":
        return float.fromhex(cell["value"])
    if logical == "Int" and kind == "int":
        return int(cell["value"])
    if logical == "Bool" and kind == "bool":
        return cell["value"]
    if logical == "Bool" and kind == "int" and cell["value"] in {"0", "1"}:
        return cell["value"] == "1"
    raise ValueError("Float cell kind mismatch")


def _float_identity(row: tuple[Any, ...]) -> tuple[Any, ...]:
    """A transported row's exact identity: each Float by its bits."""
    return tuple(v.hex() if type(v) is float else v for v in row)


def check_float_rows(observed, expected) -> None:
    """P1-P5 over decoded rows; raises ValueError on the first violation."""
    kind = expected[0]
    if kind == "bag":
        remaining = list(map(_float_identity, observed))
        for row in expected[1]:
            for index, candidate in enumerate(remaining):
                if len(candidate) == len(row) and all(
                    type(got) is str and want.admits(float.fromhex(got))
                    if isinstance(want, FloatWithin)
                    else got == _float_identity((want,))[0]
                    for want, got in zip(row, candidate)
                ):
                    del remaining[index]
                    break
            else:
                raise ValueError("Float transport bag mismatch")
        if remaining:
            raise ValueError("Float transport bag mismatch")
        return
    if kind == "merged":
        rows, signs = expected[1], expected[2]
        if Counter(tuple(map(_float_class, row)) for row in observed) != Counter(
            tuple(map(_float_class, row)) for row in rows
        ):
            raise ValueError("Float merged class multiplicity mismatch")
        for row in observed:
            for value in row:
                if type(value) is float and value == 0 and _signs((value,)) - signs:
                    raise ValueError("Float merged zero shows a sign no member has")
        return
    groups, limit = expected[1], expected[2]
    total = sum(len(group) for group in groups)
    if len(observed) != (total if limit is None else min(limit, total)):
        raise ValueError("Float ORDER row count mismatch")
    position = 0
    for group in groups:
        taken = observed[position : position + len(group)]
        if not taken:
            break
        wanted = Counter(map(_float_identity, group))
        got = Counter(map(_float_identity, taken))
        if got - wanted or (len(taken) == len(group) and got != wanted):
            raise ValueError("Float ORDER tie group mismatch")
        position += len(taken)


def float_witness(expected) -> list[tuple[Any, ...]]:
    """One observation the oracle must accept, stated from the seeds alone: a
    merged zero shows a member's sign and a window quotient a value inside."""
    kind = expected[0]
    if kind == "ordered":
        rows = [row for group in expected[1] for row in group]
        return rows if expected[2] is None else rows[: expected[2]]
    zero = -0.0 if kind == "merged" and expected[2] == {"-"} else 0.0
    return [
        tuple(
            (v.low + v.high) / 2
            if isinstance(v, FloatWithin)
            else zero
            if kind == "merged" and type(v) is float and v == 0
            else v
            for v in row
        )
        for row in expected[1]
    ]


def float_receipt_rows(target, case_id, variant_name):
    """(cells, labels, physical types) of one acceptable Float observation."""
    labels, logical, expected = FLOAT_EXPECTED[case_id, variant_name]

    def cell(value, tag):
        if value is None:
            return dict(NULL)
        if tag == "Float":
            return _float(value)
        return _bool(target, value) if tag == "Bool" else _integer(str(value))

    rows = [
        [cell(value, tag) for value, tag in zip(row, logical, strict=True)]
        for row in float_witness(expected)
    ]
    return rows, list(labels), [FLOAT_PHYSICAL[target][tag] for tag in logical]


def check_float_case(observation, document, target, case_id, variant_name):
    labels, logical, expected = FLOAT_EXPECTED[case_id, variant_name]
    columns = document["columns"]
    if [c["label"] for c in columns] != list(labels) or [
        c["logical_type"]["name"] for c in columns
    ] != list(logical):
        raise ValueError("Float positional logical metadata mismatch")
    if [m[:2] for m in observation["metadata"]] != [
        [label, FLOAT_PHYSICAL[target][tag]]
        for label, tag in zip(labels, logical, strict=True)
    ]:
        raise ValueError("Float positional physical metadata mismatch")
    observed = [
        tuple(_float_value(cell, tag) for cell, tag in zip(row, logical, strict=True))
        for row in observation["rows"]
    ]
    check_float_rows(observed, expected)


def check_emission_case(case, target, generation):
    """Receipt v3 stores each public document once, in its generation record.

    A variant carries only its SHA-256 and is bound to the one record of the
    same (case id, variant); every check reads that record's bytes."""
    if (
        generation is None
        or set(case) != {"id", "observations", "variants"}
        or [v["variant"] for v in case["variants"]]
        != list(emission.VARIANTS[case["id"]])
    ):
        raise ValueError("emission case denominator mismatch")
    observed = iter(case["observations"])
    for variant in case["variants"]:
        if set(variant) != {
            "variant",
            "public_sha256",
            "submission_before",
            "submission_after",
        }:
            raise ValueError("emission transfer fields")
        records = [
            r
            for r in generation["emission"]["records"]
            if (r["id"], r["variant"]) == (case["id"], variant["variant"])
        ]
        if len(records) != 1:
            raise ValueError("emission generation record missing or duplicated")
        data = records[0]["public"].encode("utf-8")
        if (
            hashlib.sha256(data).hexdigest() != variant["public_sha256"]
            or records[0]["public_sha256"] != variant["public_sha256"]
        ):
            raise ValueError("public artifact transfer substitution")
        document = emission_public.decode_public(data)
        before, after = variant["submission_before"], variant["submission_after"]
        if type(before) is not int or type(after) is not int or before < 0:
            raise ValueError("submission observation missing")
        expected_status = emission.expected_status(
            case["id"], variant["variant"], target
        )
        if document["status"] != expected_status or after - before != (
            1 if expected_status == "VERIFIED" else 0
        ):
            raise ValueError("compiler failure submitted or wrong outcome")
        if expected_status != "VERIFIED":
            continue
        check_emission_variant(
            next(observed, None), document, target, case["id"], variant["variant"]
        )
    if next(observed, None) is not None:
        raise ValueError("extra submitted query observations")


def check_emission_variant(observation, document, target, case_id, variant_name):
    """The independent row/metadata oracle for one VERIFIED emission submission."""
    if (
        observation is None
        or observation["sql"].encode() != document["sql"].encode()
        or observation["parameters"]
        != parameter_records(document, emission.bindings(case_id, variant_name))
    ):
        raise ValueError("emitted artifact/submission mismatch")
    check_complete(observation)
    check_identity(observation, target, "query", prepared=True)
    if (case_id, variant_name) in FLOAT_EXPECTED:
        check_float_case(observation, document, target, case_id, variant_name)
        return
    if case_id in {"R_fixed_direct", "S_fixed_named"}:
        named = case_id == "S_fixed_named"
        expected_rows = fixed_rows(
            target, named=named, empty=variant_name.startswith("empty")
        )
        if Counter(
            json.dumps(row, sort_keys=True) for row in observation["rows"]
        ) != Counter(json.dumps(row, sort_keys=True) for row in expected_rows):
            raise ValueError("fixed-value typed BAG mismatch")
        labels = emission.FIXED_NAMED_LABELS if named else emission.FIXED_LABELS
        tags = emission.FIXED_NAMED_TAGS if named else emission.FIXED_TAGS
        types = fixed_metadata(target, named=named)
        if (
            [m[0] for m in observation["metadata"]] != list(labels)
            or [m[1] for m in observation["metadata"]] != types
            or [c["logical_type"]["name"] for c in document["columns"]] != list(tags)
        ):
            raise ValueError("fixed-value positional physical/logical metadata")
        if target == "mysql" and any(
            len(m) != 9 or m[8] != 309
            for m, tag in zip(observation["metadata"], tags, strict=True)
            if tag == "Text"
        ):
            raise ValueError("fixed text result encoding metadata")
        return
    if case_id == "Q_query_parameters":
        expected_rows, labels, types = parameter_expectation(target, variant_name)
        if _bag(observation["rows"]) != _bag(expected_rows):
            raise ValueError("query parameter typed BAG mismatch")
        if [m[:2] for m in observation["metadata"]] != [
            [label, kind] for label, kind in zip(labels, types, strict=True)
        ] or [c["label"] for c in document["columns"]] != list(labels):
            raise ValueError("query parameter positional metadata mismatch")
        return
    if case_id == "P_native_identifiers":
        number = "7" if variant_name.startswith("plain") else "11"
        expected_rows = (
            []
            if variant_name.startswith("empty")
            else [[_integer(number)], [_integer(number)]]
        )
        if observation["rows"] != expected_rows:
            raise ValueError("native wrong-column regression")
        if [m[:2] for m in observation["metadata"]] != [
            ["id", 20 if target == "postgres" else 8]
        ]:
            raise ValueError("native identifier metadata")
        return
    if case_id == "L_emission_blocked" and variant_name in MEANING_VARIANTS:
        expected_rows = meaning_rows(target, variant_name)
        if Counter(
            json.dumps(row, sort_keys=True) for row in observation["rows"]
        ) != Counter(json.dumps(row, sort_keys=True) for row in expected_rows):
            raise ValueError("qualified meaning typed BAG mismatch")
        expected_logical = meaning_logical(variant_name)
        if (
            [m[0] for m in observation["metadata"]] != list(emission.LABELS)
            or [m[1] for m in observation["metadata"]]
            != meaning_metadata(target, variant_name)
            or [c["logical_type"]["name"] for c in document["columns"]]
            != list(expected_logical)
        ):
            raise ValueError("qualified meaning positional physical/logical metadata")
        return
    if (case_id, variant_name) in CHECKED_BIGINT_ROWS:
        expected_rows, label = checked_bigint_expectation(target, case_id, variant_name)
        if (
            Counter(json.dumps(row, sort_keys=True) for row in observation["rows"])
            != Counter(json.dumps(row, sort_keys=True) for row in expected_rows)
            or [m[:2] for m in observation["metadata"]]
            != [[label, 20 if target == "postgres" else 8]]
            or [(c["label"], c["logical_type"]["name"]) for c in document["columns"]]
            != [(label, "Int")]
        ):
            raise ValueError("checked bigint typed BAG or metadata mismatch")
        return
    if case_id == "V_row_blocked" and variant_name in BOOL_PROJECTIONS:
        expected, label, code = bool_projection(target, variant_name)
        if (
            Counter(json.dumps(row, sort_keys=True) for row in observation["rows"])
            != Counter(json.dumps(row, sort_keys=True) for row in expected)
            or [m[:2] for m in observation["metadata"]] != [[label, code]]
            or [(c["label"], c["logical_type"]["name"]) for c in document["columns"]]
            != [(label, "Bool")]
        ):
            raise ValueError(f"{variant_name} typed BAG or metadata mismatch")
        return
    if (case_id, variant_name) == ("L_relation_membership", "select_truth"):
        expected_rows = membership_truth_rows(target)
        # BAG multiplicity, not order: this query authors no ordering.
        if Counter(
            json.dumps(row, sort_keys=True) for row in observation["rows"]
        ) != Counter(json.dumps(row, sort_keys=True) for row in expected_rows):
            raise ValueError("three-valued membership table mismatch")
        labels = emission.MEMBERSHIP_TRUTH_LABELS
        metadata = observation["metadata"]
        if [m[0] for m in metadata] != list(labels) or [m[1] for m in metadata] != [
            16 if target == "postgres" else 8
        ] * len(labels):
            raise ValueError("membership positional physical metadata mismatch")
        if [(c["label"], c["logical_type"]["name"]) for c in document["columns"]] != [
            (label, "Bool") for label in labels
        ]:
            raise ValueError("membership positional logical metadata mismatch")
        return
    if variant_name == "truth_table":
        expected_rows = truth_rows(target)
        # BAG multiplicity, not order: this query authors no ordering.
        if Counter(
            json.dumps(row, sort_keys=True) for row in observation["rows"]
        ) != Counter(json.dumps(row, sort_keys=True) for row in expected_rows):
            raise ValueError("three-valued AND/OR table mismatch")
        metadata = observation["metadata"]
        if [m[0] for m in metadata] != list(emission.TRUTH_LABELS) or [
            m[1] for m in metadata
        ] != [16 if target == "postgres" else 8] * len(emission.TRUTH_LABELS):
            raise ValueError("three-valued positional physical metadata mismatch")
        if [c["logical_type"]["name"] for c in document["columns"]] != ["Bool"] * len(
            emission.TRUTH_LABELS
        ):
            raise ValueError("three-valued positional logical metadata mismatch")
        return
    if case_id == "L_relation_collect":
        check_collect_case(observation, document, variant_name)
        return
    if case_id == "L_retained_collection":
        check_retained_collection(observation, document, variant_name)
        return
    if case_id == "Q_table_function_series":
        expected_rows, labels, types = series_expectation(target, variant_name)
        if (
            Counter(json.dumps(row, sort_keys=True) for row in observation["rows"])
            != Counter(json.dumps(row, sort_keys=True) for row in expected_rows)
            or [m[0] for m in observation["metadata"]] != list(labels)
            or [m[1] for m in observation["metadata"]] != types
            or [c["label"] for c in document["columns"]] != list(labels)
        ):
            raise ValueError("series BAG or metadata mismatch")
        return
    if case_id == "Q_values_rows":
        expected_rows, labels, types = values_expectation(target, variant_name)
        if (
            Counter(json.dumps(row, sort_keys=True) for row in observation["rows"])
            != Counter(json.dumps(row, sort_keys=True) for row in expected_rows)
            or [m[0] for m in observation["metadata"]] != list(labels)
            or [m[1] for m in observation["metadata"]] != types
            or [c["label"] for c in document["columns"]] != list(labels)
        ):
            raise ValueError("VALUES typed BAG or metadata mismatch")
        return
    if case_id in {"W_join_shapes", "W_join_values", "V_join_full", "V_join_nullsafe"}:
        expected_rows = join_rows(variant_name, target)
        if Counter(
            json.dumps(row, sort_keys=True) for row in observation["rows"]
        ) != Counter(json.dumps(row, sort_keys=True) for row in expected_rows):
            raise ValueError("JOIN typed BAG mismatch")
        labels = emission.JOIN_LABELS[variant_name]
        metadata = observation["metadata"]
        if [m[0] for m in metadata] != list(labels) or [
            m[1] for m in metadata
        ] != join_metadata(target, variant_name):
            raise ValueError("JOIN positional physical metadata mismatch")
        logical = (
            ["Int", "Int", "Int", "Int", "Bool", "Float", "Bool"]
            if variant_name == "left_scalar_projections"
            else ["Int"] * len(labels)
        )
        if [c["label"] for c in document["columns"]] != list(labels) or [
            c["logical_type"]["name"] for c in document["columns"]
        ] != logical:
            raise ValueError("JOIN positional logical metadata mismatch")
        if variant_name == "left_scalar_projections" and [
            c["nullable"] for c in document["columns"]
        ] != [False, True, False, True, False, False, "unknown"]:
            raise ValueError("JOIN scalar projection nullability mismatch")
        # `same_value` narrows no output, also under INNER (D77.52).
        if case_id == "V_join_nullsafe" and [
            c["nullable"] for c in document["columns"]
        ] != [variant_name == "right_nulls", True, variant_name == "left_nulls", True]:
            raise ValueError("null-safe JOIN nullability mismatch")
        return
    if (case_id, variant_name) in MIGRATED_JOIN_ROWS:
        expected_rows = MIGRATED_JOIN_ROWS[case_id, variant_name]
        if Counter(
            json.dumps(row, sort_keys=True) for row in observation["rows"]
        ) != Counter(json.dumps(row, sort_keys=True) for row in expected_rows):
            raise ValueError("migrated JOIN typed BAG mismatch")
        labels = MIGRATED_JOIN_LABELS[case_id, variant_name]
        metadata = observation["metadata"]
        if [m[0] for m in metadata] != list(labels) or [m[1] for m in metadata] != [
            20 if target == "postgres" else 8
        ] * len(labels):
            raise ValueError("migrated JOIN physical metadata mismatch")
        if [c["label"] for c in document["columns"]] != list(labels) or any(
            c["logical_type"]["name"] != "Int" for c in document["columns"]
        ):
            raise ValueError("migrated JOIN logical metadata mismatch")
        return
    if case_id in emission.AGGREGATE_CASES:
        expected_rows = aggregate_rows(target, case_id, variant_name)
        if Counter(
            json.dumps(row, sort_keys=True) for row in observation["rows"]
        ) != Counter(json.dumps(row, sort_keys=True) for row in expected_rows):
            raise ValueError("aggregate typed BAG mismatch")
        labels = emission.aggregate_labels(
            emission.AGGREGATE_LABELS, case_id, variant_name
        )
        logical = emission.aggregate_labels(
            emission.AGGREGATE_LOGICAL, case_id, variant_name
        )
        metadata = observation["metadata"]
        if [m[0] for m in metadata] != list(labels) or [
            m[1] for m in metadata
        ] != aggregate_types(target, case_id, variant_name):
            raise ValueError("aggregate positional physical metadata mismatch")
        if [c["label"] for c in document["columns"]] != list(labels) or [
            c["logical_type"]["name"] for c in document["columns"]
        ] != list(logical):
            raise ValueError("aggregate positional logical metadata mismatch")
        return
    if case_id == "G_scan_row_domains":
        expected_rows, labels, physical, ordered = row_domain_expectation(
            target, variant_name
        )
        rows_match = (
            observation["rows"] == expected_rows
            if ordered
            else _bag(observation["rows"]) == _bag(expected_rows)
        )
        if (
            not rows_match
            or [m[:2] for m in observation["metadata"]]
            != [list(pair) for pair in zip(labels, physical, strict=True)]
            or [(c["label"], c["logical_type"]["name"]) for c in document["columns"]]
            != [(label, "Int") for label in labels]
        ):
            raise ValueError("row-domain typed rows or metadata mismatch")
        return
    if case_id == "M_metamorphic_composition":
        expected_rows, labels, physical = metamorphic_expectation(target, variant_name)
        if (
            _bag(observation["rows"]) != _bag(expected_rows)
            or [m[:2] for m in observation["metadata"]]
            != [list(pair) for pair in zip(labels, physical, strict=True)]
            or [(c["label"], c["logical_type"]["name"]) for c in document["columns"]]
            != [(label, "Int") for label in labels]
        ):
            raise ValueError("metamorphic premise typed BAG or metadata mismatch")
        return
    if case_id in {"T_row_direct", "U_row_named"}:
        expected_rows = row_result_rows(target, empty=variant_name.startswith("empty"))
        if Counter(
            json.dumps(row, sort_keys=True) for row in observation["rows"]
        ) != Counter(json.dumps(row, sort_keys=True) for row in expected_rows):
            raise ValueError("row stage typed BAG mismatch")
        metadata = observation["metadata"]
        if [m[0] for m in metadata] != list(emission.ROW_LABELS) or [
            m[1] for m in metadata
        ] != row_result_metadata(target):
            raise ValueError("row stage positional physical metadata mismatch")
        if [c["logical_type"]["name"] for c in document["columns"]] != list(
            emission.ROW_LOGICAL
        ) or [c["label"] for c in document["columns"]] != list(emission.ROW_LABELS):
            raise ValueError("row stage positional logical metadata mismatch")
        return
    if case_id in emission.SET_CASES or ((case_id, variant_name) in SET_MIGRATED):
        check_set_case(observation, document, target, case_id, variant_name)
        return
    if case_id in emission.RESULT_CASES or ((case_id, variant_name) in RESULT_MIGRATED):
        check_result_case(observation, document, target, case_id, variant_name)
        return
    if case_id in emission.WINDOW_CASES:
        key = window_key(case_id, variant_name)
        expected = WINDOW_EXPECTATIONS[key]
        if Counter(
            json.dumps(row, sort_keys=True) for row in observation["rows"]
        ) != Counter(json.dumps(row, sort_keys=True) for row in expected):
            raise ValueError("window typed row multiset mismatch")
        metadata = observation["metadata"]
        labels = WINDOW_LABELS[key]
        logical = WINDOW_COLUMNS[key]
        physical = window_metadata(target, key)
        if [m[0] for m in metadata] != list(labels) or [
            m[1] for m in metadata
        ] != physical:
            raise ValueError("window positional physical metadata mismatch")
        if [c["logical_type"]["name"] for c in document["columns"]] != list(
            logical
        ) or [c["label"] for c in document["columns"]] != list(labels):
            raise ValueError("window positional logical metadata mismatch")
        return
    named = case_id in {
        "M_named_chain",
        "N_imported_chain",
        "O_named_later",
        "L_let_relations",
        "L_relation_exists",
        "L_relation_scalar",
        "L_relation_membership",
    }
    expected_rows = (chain_rows if named else emission_rows)(
        target, empty=variant_name == "empty"
    )
    if (case_id, variant_name) in FILTERED_VARIANTS:
        expected_rows = positive_id_rows(expected_rows)
    if Counter(
        json.dumps(row, sort_keys=True) for row in observation["rows"]
    ) != Counter(json.dumps(row, sort_keys=True) for row in expected_rows):
        raise ValueError("emission typed row multiset mismatch")
    metadata = observation["metadata"]
    types = [25, 20, 16, 1700, 701] if target == "postgres" else [253, 8, 1, 246, 5]
    labels = emission.CHAIN_LABELS if named else emission.LABELS
    logical = emission.CHAIN_LOGICAL if named else emission.LOGICAL
    if named:
        types.append(20 if target == "postgres" else 8)
    if [m[0] for m in metadata] != list(labels) or [m[1] for m in metadata] != types:
        raise ValueError("emission positional physical metadata mismatch")
    if [c["logical_type"]["name"] for c in document["columns"]] != list(logical) or [
        c["label"] for c in document["columns"]
    ] != list(labels):
        raise ValueError("emission positional logical metadata mismatch")
    if target == "postgres" and any(m[6] is not None for m in metadata):
        raise ValueError("unavailable nullability was invented")


def _bag(rows):
    return Counter(json.dumps(row, sort_keys=True) for row in rows)


def _support(bag):
    return Counter(set(bag))


def check_relations(receipt_cases):
    """Slice15 metamorphic laws over one full run's own VERIFIED submissions.

    Every law relates executions of distinct generated artifacts and reads no case
    oracle, so an oracle that agrees with a wrong result still has to satisfy it.
    Each premise is stated beside its law; it holds by the authored sources alone.
    """
    rows, refused = {}, set()
    for case in receipt_cases:
        observed = iter(case["observations"])
        if case["id"] == "A_legacy":
            rows["A_legacy", ""] = next(observed)["rows"]
        elif case["id"] in emission.VARIANTS:
            for variant in case["variants"]:
                if variant["submission_after"] != variant["submission_before"]:
                    rows[case["id"], variant["variant"]] = next(observed)["rows"]
                else:
                    refused.add((case["id"], variant["variant"]))

    def bag(case, variant=""):
        return _bag(rows[case, variant])

    def columns(case, variant, *positions):
        return _bag([[row[i] for i in positions] for row in rows[case, variant]])

    # L: every rows.id; an ANTI join against an empty right input keeps them all.
    left = bag("O_result_membership", "anti_limit0")
    # W/left_marker has its own qualified INT source; retain its authored bag
    # instead of comparing it to the separate BIGINT corpus used by L.
    safe_left = _bag([[_int(value)] for value in ("5", "5", "0", "1")])
    # A = sa.key (`b except all a` with an empty a); S_set_forms unions A with B.
    union_all = bag("S_set_forms", "union_all")
    a = bag("S_set_multiplicity", "empty_right")
    b = union_all - a
    forms = {v: bag("S_set_forms", v) for v in emission.VARIANTS["S_set_forms"]}
    nesting = {v: bag("S_set_nesting", v) for v in emission.VARIANTS["S_set_nesting"]}
    limits = {v: bag("O_result_limit", v) for v in emission.VARIANTS["O_result_limit"]}
    ranking = [
        [int(value["value"]) for value in row]
        for row in rows["A_window_ranking", "peers"]
    ]
    ids = [row[0] for row in ranking]
    laws = {
        # F1: binding an eligible literal as a parameter never changes the rows.
        **{
            f"F1 {case} {variant}": bag(case, variant)
            == bag(case, variant.replace("preserve", "bind"))
            for case in (
                "P_native_identifiers",
                "R_fixed_direct",
                "S_fixed_named",
                "S_set_literals",
            )
            for variant in emission.VARIANTS[case]
            if "preserve" in variant
        },
        # F2: renaming through a producer or moving it to another module is invisible;
        # naming a different column is not.
        "F2 named producer": bag("P_native_identifiers", "named_preserve")
        == bag("P_native_identifiers", "preserve"),
        "F2 imported module": bag("S_fixed_named", "named_preserve")
        == bag("S_fixed_named", "imported_preserve"),
        "F2 row producer": bag("U_row_named", "named_preserve")
        == bag("T_row_direct", "table_preserve")
        and bag("U_row_named", "imported_bind") == bag("T_row_direct", "query_bind")
        and bag("U_row_named", "empty_preserve")
        == bag("T_row_direct", "empty_preserve"),
        "F2 column identity": bag("P_native_identifiers", "plain_preserve")
        != bag("P_native_identifiers", "preserve"),
        # F3: the six SET forms follow from the two operand BAGs; X op X laws.
        "F3 operands": a <= union_all,
        "F3 intersect": forms["intersect_all"] == a & b
        and forms["intersect_distinct"] == _support(a & b),
        "F3 except": forms["except_all"] == a - b
        and forms["except_distinct"] == _support(a) - _support(b),
        "F3 union distinct": forms["union_distinct"] == _support(union_all),
        "F3 distinct quotient": bag("S_set_multiplicity", "intersect_distinct")
        == _support(bag("S_set_multiplicity", "intersect_all")),
        "F3 empty operand": bag("S_set_multiplicity", "empty_left") == Counter(),
        "F3 self union all": all(
            count % 2 == 0
            for case, variant in (
                ("S_set_domains", "float_union_all"),
                ("S_set_domains", "timestamp_union_all"),
                ("S_set_boundaries", "ordered_operands"),
                ("S_set_producers", "grouped_union"),
                ("S_set_producers", "satisfying_union"),
                ("S_set_literals", "preserve"),
            )
            # MySQL refuses ordered_operands, whose relation picks among tied rows and is
            # read twice: a refused input of the run has no execution to relate.
            if (case, variant) not in refused
            for count in bag(case, variant).values()
        )
        and set(bag("S_set_boundaries", "distinct_operand").values()) == {2},
        "F3 self union distinct": all(
            set(bag("S_set_domains", v).values()) == {1}
            for v in (
                "text_union_distinct",
                "bool_union_distinct",
                "timestamp_union_distinct",
            )
        ),
        "F3 distinct support": bag("O_result_distinct", "visible_int")
        == _support(left),
        # F4: a filter commutes with UNION ALL, NULL-dropping included.
        "F4 filter over union": bag("M_metamorphic_composition", "union_filter_outer")
        == bag("M_metamorphic_composition", "union_filter_operands"),
        # F5: SEMI and ANTI against one right input partition the left BAG.
        "F5 empty right": bag("O_result_membership", "semi_limit0") == Counter(),
        "F5 limited right": bag("O_result_membership", "semi_limit1")
        + bag("O_result_membership", "anti_limit1")
        == left,
        "F5 join partition": bag("W_join_shapes", "semi") + bag("W_join_shapes", "anti")
        == left
        and _support(bag("W_join_shapes", "semi"))
        == _support(bag("W_join_shapes", "inner")),
        "F5 cross": bag("W_join_shapes", "cross")
        == Counter({row: count * left.total() for row, count in left.items()}),
        "F5 set membership": bag("S_set_membership", "semi_except")
        + bag("S_set_membership", "anti_except")
        == bag("S_set_membership", "semi_intersect")
        + bag("S_set_membership", "anti_intersect"),
        # F6: LIMIT over the same order does not commute with a filter.
        "F6 limit": limits["zero"] == Counter()
        and limits["positive"] <= left
        and limits["positive"].total() <= 2,
        "F6 noncommutation": limits["inner_then_filter"] <= limits["filter_then_limit"]
        and limits["inner_then_filter"] != limits["filter_then_limit"],
        # F7: GLOBAL over no row is one row; GROUPED over no row is none.
        "F7 global": bag("X_aggregate_global", "where_false")
        == bag("X_aggregate_global", "empty")
        and bag("X_aggregate_global", "empty").total() == 1,
        "F7 grouped": bag("X_aggregate_grouped", "empty") == Counter()
        and bag("Y_aggregate_constant", "empty") == Counter(),
        "F7 global operand": bag("S_set_producers", "global_empty_union")
        == Counter({row: 2 for row in columns("X_aggregate_global", "empty", 0)}),
        # F8: a, b and c are one authored body, so A-A-A is empty while A-(A-A)
        # and (A+A)-A are A; SET columns are positional.
        "F8 nesting": nesting["left_fold_except"] == Counter()
        and nesting["right_nested_except"] == _support(nesting["mixed_union_except"])
        and nesting["right_nested_except"] != nesting["left_fold_except"],
        "F8 position": columns("S_set_positions", "renamed_labels_union_all", 0)
        == union_all,
        # F9: selected/hidden QUALIFY define the same right membership set.
        # SEMI and ANTI partition the left BAG; an independently executed ranking
        # selects its first two rows, so a coordinated base-scan shortcut fails.
        # Named windows still equal their inline twins and ranks follow peers.
        "F9 named window": bag("A_window_named", "shared")
        == columns("A_window_ranking", "peers", 0, 2, 3),
        "F9 qualify partition": bag("A_window_qualify", "selected")
        + bag("A_window_qualify", "hidden")
        == left
        and not (
            bag("A_window_qualify", "selected") & bag("A_window_qualify", "hidden")
        ),
        "F9 qualify selection": bag("A_window_qualify", "selected")
        == _bag(
            [
                [row[0]]
                for row in rows["A_window_ranking", "peers"]
                if int(row[1]["value"]) <= 2
            ]
        ),
        "F9 peers": sorted(row[1] for row in ranking) == list(range(1, len(ids) + 1))
        and all(
            row[2] == 1 + sum(i < row[0] for i in ids)
            and row[3] == 1 + len({i for i in ids if i < row[0]})
            for row in ranking
        ),
        # F10: outer JOINs keep their preserved side and null-extend jointly.
        "F10 left": all(
            len({row[i] == NULL for i in (1, 2, 3, 4)}) == 1
            for row in rows["W_join_values", "left_marker"]
        )
        and _support(columns("W_join_values", "left_marker", 0)) == _support(safe_left),
        "F10 right": _support(columns("W_join_values", "right_accumulated", 1))
        == _support(left),
        "F10 chain": _support(
            columns("M_metamorphic_composition", "join_chain_accumulated", 1)
        )
        == _support(bag("A_legacy"))
        and bag("M_metamorphic_composition", "join_chain_accumulated").total()
        >= bag("A_legacy").total(),
    }
    broken = [name for name, holds in laws.items() if not holds]
    if broken:
        raise ValueError("metamorphic relation violated: " + ", ".join(broken))


def check_console_case(case, target, generation):
    """Slice13: installed-console documents consumed exactly like API documents.

    The console bytes are identified by SHA-256 against the API record of the
    same input, whose full bytes the receipt carries."""
    expected = emission.console_inputs(target)
    if (
        generation is None
        or set(case) != {"id", "observations", "witnesses"}
        or [(w["witness"], w["id"], w["variant"]) for w in case["witnesses"]]
        != [(i["witness"], i["id"], i["variant"]) for i in expected]
    ):
        raise ValueError("console case denominator mismatch")
    api = {(r["id"], r["variant"]): r for r in generation["emission"]["records"]}
    console = {r["witness"]: r for r in generation["console"]["records"]}
    observed = iter(case["observations"])
    for witness, item in zip(case["witnesses"], expected, strict=True):
        if set(witness) != {
            "witness",
            "id",
            "variant",
            "public_sha256",
            "submission_before",
            "submission_after",
        }:
            raise ValueError("console transfer fields")
        api_record = api[item["id"], item["variant"]]
        data = api_record["public"].encode("utf-8")
        if (
            witness["public_sha256"] != hashlib.sha256(data).hexdigest()
            or witness["public_sha256"] != console[item["witness"]]["public_sha256"]
        ):
            raise ValueError("console artifact transfer substitution")
        document = emission_public.decode_public(data)
        before, after = witness["submission_before"], witness["submission_after"]
        if type(before) is not int or type(after) is not int or before < 0:
            raise ValueError("console submission observation missing")
        expected_status = emission.expected_status(item["id"], item["variant"], target)
        if document["status"] != expected_status or after - before != (
            1 if expected_status == "VERIFIED" else 0
        ):
            raise ValueError("console compiler failure submitted or wrong outcome")
        if expected_status != "VERIFIED":
            continue
        check_emission_variant(
            next(observed, None), document, target, item["id"], item["variant"]
        )
    if next(observed, None) is not None:
        raise ValueError("extra submitted console observations")


def _integer(value: str) -> dict[str, str]:
    return {"kind": "int", "value": value}


def _text(value: str) -> dict[str, str]:
    return {"kind": "text", "value": value}


# Slice9 window oracles. The emission source holds four rows whose `order.id`
# values are 0, 1 and a duplicated 9007199254740993, so ordering by that
# non-null key gives one peer group and no target's NULL posture can move a
# result. Every value below is derived from those rows by hand.
WINDOW_BIG = "9007199254740993"


def _float(value: float) -> dict[str, str]:
    return {"kind": "float", "value": float.hex(value)}


WINDOW_EXPECTATIONS = {
    # row_number numbers the peers 3 and 4 while rank and dense_rank both give
    # them 3, which is exactly what separates the three identities.
    "A_window_ranking": [
        [_integer("0"), _integer("1"), _integer("1"), _integer("1")],
        [_integer("1"), _integer("2"), _integer("2"), _integer("2")],
        [_integer(WINDOW_BIG), _integer("3"), _integer("3"), _integer("3")],
        [_integer(WINDOW_BIG), _integer("4"), _integer("3"), _integer("3")],
    ],
    # Each partition is its own key, so every row is the only peer rank in its
    # partition: percent_rank is 0 and cume_dist is 1, both exact in binary64.
    # ntile(2) splits the four ordered rows into two buckets of two.
    "A_window_distribution": [
        [_integer("0"), _float(0.0), _float(1.0), _integer("1")],
        [_integer("1"), _float(0.0), _float(1.0), _integer("1")],
        [_integer(WINDOW_BIG), _float(0.0), _float(1.0), _integer("2")],
        [_integer(WINDOW_BIG), _float(0.0), _float(1.0), _integer("2")],
    ],
    # lag carries its explicit 0 default at the first row; lead has no default
    # and is NULL past the last row.
    "A_window_navigation": [
        [_integer("0"), _integer("0"), _integer("1")],
        [_integer("1"), _integer("0"), _integer(WINDOW_BIG)],
        [_integer(WINDOW_BIG), _integer("1"), _integer(WINDOW_BIG)],
        [_integer(WINDOW_BIG), _integer(WINDOW_BIG), {"kind": "null"}],
    ],
}
# ROWS BETWEEN 1 PRECEDING AND CURRENT ROW is a physical two-row frame, so the
# duplicated key does not merge the last two frames.
WINDOW_EXPECTATIONS["A_window_frame_rows"] = [
    [_integer("0"), _integer("0"), _integer("0")],
    [_integer("1"), _integer("0"), _integer("1")],
    [_integer(WINDOW_BIG), _integer("1"), _integer(WINDOW_BIG)],
    [_integer(WINDOW_BIG), _integer(WINDOW_BIG), _integer(WINDOW_BIG)],
]
# RANGE BETWEEN 1 PRECEDING AND CURRENT ROW is a value frame over the key, so
# both peers see only the peer group itself.
WINDOW_EXPECTATIONS["A_window_frame_range"] = [
    [_integer("0"), _integer("0"), _integer("1")],
    [_integer("1"), _integer("0"), _integer("1")],
    [_integer("5"), _integer("5"), _integer("1")],
    [_integer("5"), _integer("5"), _integer("1")],
]
# GROUPS counts peer groups and EXCLUDE CURRENT ROW removes only this row, so a
# peer of the same group stays in the frame and the first row's frame is empty.
WINDOW_EXPECTATIONS["A_window_groups"] = [
    [_integer("0"), {"kind": "null"}],
    [_integer("1"), _integer("0")],
    [_integer(WINDOW_BIG), _integer("1")],
    [_integer(WINDOW_BIG), _integer("1")],
]
# Two uses of one named declaration observe the same specification.
WINDOW_EXPECTATIONS["A_window_named"] = [
    [_integer("0"), _integer("1"), _integer("1")],
    [_integer("1"), _integer("2"), _integer("2")],
    [_integer(WINDOW_BIG), _integer("3"), _integer("3")],
    [_integer(WINDOW_BIG), _integer("3"), _integer("3")],
]
# G1/G4 over "phase66 agg é" by rid 10..14 (value 10,NULL,20,NULL,30): each use
# keeps its own complete window. `earliest` keeps its one-preceding-row frame (a
# collapse onto the plain use's default frame would read 10 on every row), and
# lag and first_value respect NULL values (ignoring them would give rid 12 ->
# 10/20 and rid 14 -> 20/30).
WINDOW_EXPECTATIONS["A_window_named_use_local"] = [
    [_integer("10"), {"kind": "null"}, _integer("10")],
    [_integer("11"), _integer("10"), _integer("10")],
    [_integer("12"), {"kind": "null"}, {"kind": "null"}],
    [_integer("13"), _integer("20"), _integer("20")],
    [_integer("14"), {"kind": "null"}, {"kind": "null"}],
]
# G8: right QUALIFY retains keys 0 and 1. SEMI keeps those left rows;
# ANTI keeps both BIG occurrences. A base-table shortcut yields all / none.
WINDOW_EXPECTATIONS["A_window_qualify_selected"] = [
    [_integer("0")],
    [_integer("1")],
]
WINDOW_EXPECTATIONS["A_window_qualify_hidden"] = [
    [_integer(WINDOW_BIG)],
    [_integer(WINDOW_BIG)],
]
# PostgreSQL int8 is OID 20 and float8 is OID 701; MySQL LONGLONG is 8 and
# DOUBLE is 5. A ranking or bucket result is the target's own signed64.
WINDOW_PHYSICAL = {
    "postgres": {"Int": 20, "Float": 701, "Bucket": 23},
    "mysql": {"Int": 8, "Float": 5, "Bucket": 8},
}
# A bucket result is not an ordinary Int on every target: PostgreSQL's ntile
# sends int4 where its ranking functions send int8.
WINDOW_WIDTHS = {"A_window_distribution": ("Int", "Float", "Float", "Bucket")}
WINDOW_COLUMNS = {
    "A_window_ranking": ("Int", "Int", "Int", "Int"),
    "A_window_distribution": ("Int", "Float", "Float", "Int"),
    "A_window_navigation": ("Int", "Int", "Int"),
    "A_window_frame_rows": ("Int", "Int", "Int"),
    "A_window_frame_range": ("Int", "Int", "Int"),
    "A_window_groups": ("Int", "Int"),
    "A_window_named": ("Int", "Int", "Int"),
    "A_window_named_use_local": ("Int", "Int", "Int"),
    "A_window_qualify_selected": ("Int",),
    "A_window_qualify_hidden": ("Int",),
}
WINDOW_LABELS = {
    "A_window_ranking": ("record_id", "numbered", "ranked", "densely"),
    "A_window_distribution": ("record_id", "fraction", "cumulative", "bucket"),
    "A_window_navigation": ("record_id", "previous", "upcoming"),
    "A_window_frame_rows": ("record_id", "earliest", "latest"),
    "A_window_frame_range": ("record_id", "earliest", "w"),
    "A_window_groups": ("record_id", "peers"),
    "A_window_named": ("record_id", "ranked", "densely"),
    "A_window_named_use_local": ("record_id", "previous", "earliest"),
    "A_window_qualify_selected": ("record_id",),
    "A_window_qualify_hidden": ("record_id",),
}


def window_metadata(target: str, key: str) -> list[int]:
    """The physical type each window output column actually arrives as."""

    if key == "A_window_frame_range":
        return [
            23 if target == "postgres" else 3,
            23 if target == "postgres" else 8,
            20 if target == "postgres" else 8,
        ]
    widths = WINDOW_WIDTHS.get(key) or WINDOW_COLUMNS[key]
    return [WINDOW_PHYSICAL[target][name] for name in widths]


def window_key(case_id: str, variant: str) -> str:
    """The oracle key for one window case, splitting the two-variant families."""

    if case_id in {"A_window_frame", "A_window_qualify"}:
        return f"{case_id}_{variant}"
    if (case_id, variant) == ("A_window_named", "use_local"):
        return "A_window_named_use_local"
    return case_id


def expected_rows(case: str) -> list[list[dict[str, str]]]:
    # These literals are the oracle, not the observer's encoding of its results.
    if case == "A_legacy":
        return [[_integer("1")], [_integer("1")]]
    if case == "B_result":
        return [
            [_integer("7"), {"kind": "null"}],
            [_integer("7"), {"kind": "null"}],
            [_integer("9007199254740993"), _text(TEXT)],
        ]
    if case == "C_parameters":
        return [
            [_integer("9007199254740993"), _text(TEXT), _integer("9007199254740993")]
        ]
    raise ValueError("no row oracle for case")


SCALAR_CELL_KINDS = frozenset(
    {"bool", "int", "text", "bytes", "datetime", "uuid", "float", "decimal"}
)


def check_cell(cell: Any, *, array: bool = True) -> None:
    """Receipt v3's closed cell vocabulary: a scalar cell, the null cell, or
    (D-S08-11) one 'array' cell whose items are scalar or null cells."""
    if type(cell) is not dict:
        raise ValueError("malformed result cell")
    kind = cell.get("kind")
    if kind == "null" and set(cell) == {"kind"}:
        return
    if array and kind == "array" and set(cell) == {"kind", "items"}:
        if type(cell["items"]) is not list:
            raise ValueError("malformed array cell")
        for item in cell["items"]:
            check_cell(item, array=False)
        return
    if (
        kind not in SCALAR_CELL_KINDS
        or set(cell) != {"kind", "value"}
        or type(cell["value"]) is not (bool if kind == "bool" else str)
    ):
        raise ValueError("unknown or malformed result cell")


def check_complete(observation: dict[str, Any]) -> None:
    keys = {
        "sql",
        "sql_sha256",
        "parameters",
        "identity",
        "prepared",
        "buffering",
        "status",
        "execute",
        "fetch",
        "close",
        "metadata",
        "rows",
        "diagnostics",
        "failures",
        "cursor_type",
        "api",
        "native",
    }
    if (
        set(observation) != keys
        or type(observation["sql"]) is not str
        or type(observation["parameters"]) is not list
        or type(observation["rows"]) is not list
    ):
        raise ValueError("malformed observation")
    if observation["native"] is not None:
        verify_native(observation)
    elif observation["api"] != observation["cursor_type"]:
        raise ValueError("cursor API identity")
    if (
        observation["sql"] != "CREDENTIAL_MANAGEMENT"
        and observation["sql_sha256"]
        != hashlib.sha256(observation["sql"].encode()).hexdigest()
    ):
        raise ValueError("SQL byte identity mismatch")
    if observation["fetch"] == "success":
        metadata = observation["metadata"]
        if (
            not isinstance(metadata, list)
            or not metadata
            or any(
                not isinstance(column, list) or len(column) < 7 for column in metadata
            )
            or any(len(row) != len(metadata) for row in observation["rows"])
        ):
            raise ValueError("incomplete positional metadata")
        for row in observation["rows"]:
            for cell in row:
                check_cell(cell)
    elif observation["fetch"] == "not_applicable" and (
        observation["metadata"] is not None or observation["rows"] != []
    ):
        raise ValueError("unexpected unobserved result")
    if (
        observation.get("status") != "success"
        or observation.get("execute") != "success"
        or observation.get("fetch") not in {"success", "not_applicable"}
        or observation.get("close") != "success"
        or observation.get("failures") != []
        or observation.get("diagnostics", {}).get("complete") is not True
    ):
        raise ValueError("incomplete observation")
    diagnostic = observation["diagnostics"]
    if (
        set(diagnostic) != {"protocol", "total", "details", "complete"}
        or (
            diagnostic["protocol"] == "postgres_notices"
            and diagnostic["total"] is not None
        )
        or (
            diagnostic["protocol"] == "mysql_warnings"
            and (
                type(diagnostic["total"]) is not int
                or diagnostic["total"] != len(diagnostic["details"])
            )
        )
    ):
        raise ValueError("diagnostic completeness mismatch")


def check_identity(
    observation: dict[str, Any],
    target: str,
    identity: str,
    *,
    prepared: bool = False,
    transaction_control: bool = False,
) -> None:
    if transaction_control and (
        identity != "query"
        or observation["sql"] != "BEGIN"
        or observation["parameters"] != []
        or prepared
    ):
        raise ValueError("transaction purpose substitution")
    native = (
        target == "mysql"
        and not transaction_control
        and (identity == "query" or observation.get("api") == API)
    )
    if (
        observation.get("identity") != identity
        or observation.get("prepared")
        is not (prepared or target == "postgres" or native)
        or observation.get("buffering")
        != ("client_complete" if target == "postgres" else "unbuffered")
        or observation.get("diagnostics", {}).get("protocol")
        != ("postgres_notices" if target == "postgres" else "mysql_warnings")
    ):
        raise ValueError("observation identity or protocol substitution")
    if native:
        verify_native(observation)
    elif observation.get("native") is not None:
        raise ValueError("unexpected native route")
    elif observation.get("api") != (
        "psycopg.RawCursor"
        if target == "postgres"
        else "mysql.connector.cursor.MySQLCursorPrepared"
        if prepared
        else "mysql.connector.cursor.MySQLCursor"
    ):
        raise ValueError("cursor route identity")


def check_rows(observation: dict[str, Any], case: str, target: str) -> None:
    check_complete(observation)
    expected = expected_rows(case)
    actual = observation["rows"]
    if case == "A_legacy":
        actual_bag = Counter(json.dumps(row, sort_keys=True) for row in actual)
        expected_bag = Counter(json.dumps(row, sort_keys=True) for row in expected)
        if actual_bag != expected_bag:
            raise ValueError("BAG result mismatch")
    elif actual != expected:
        raise ValueError("ordered result or value type mismatch")
    names = {
        "A_legacy": ["id"],
        "B_result": ["id", "note"],
        "C_parameters": ["a", "txt", "again"],
    }[case]
    types = {
        "postgres": {
            "A_legacy": [20],
            "B_result": [20, 1043],
            "C_parameters": [20, 25, 20],
        },
        "mysql": {"A_legacy": [8], "B_result": [8, 253], "C_parameters": [8, 253, 8]},
    }[target][case]
    metadata = observation.get("metadata")
    if (
        not isinstance(metadata, list)
        or [m[0] for m in metadata] != names
        or [m[1] for m in metadata] != types
    ):
        raise ValueError("positional metadata mismatch")
    if any(len(m) < 7 for m in metadata):
        raise ValueError("incomplete protocol metadata")
    if target == "postgres" and any(m[6] is not None for m in metadata):
        raise ValueError("unavailable nullability metadata was invented")


def check_server_error(
    observation: dict[str, Any], target: str, *, privilege: bool = False
) -> None:
    expected = (
        ("42501" if privilege else "22012")
        if target == "postgres"
        else ("42000" if privilege else "42S22")
    )
    failures = observation.get("failures", [])
    native = target == "mysql" and observation.get("api") == API
    # The native layer is not uniform: MySQL resolves a missing column while it
    # prepares the statement, but checks the CREATE DATABASE privilege only when
    # the prepared statement executes.
    at_prepare = native and not privilege
    stage = "prepare" if at_prepare else "execute"
    if (
        observation.get("status") != "failed"
        or observation.get("execute") != ("not_started" if at_prepare else "failed")
        or observation.get("close") != "success"
        or len(failures) != 1
        or failures[0].get("stage") != stage
        or failures[0].get("sqlstate") != expected
        or (
            target == "mysql"
            and failures[0].get("vendor_code") != (1044 if privilege else 1054)
        )
        or observation.get("diagnostics", {}).get("complete") is not True
    ):
        raise ValueError("wrong failure layer or exact server error")
    if target == "mysql":
        diagnostic = observation["diagnostics"]
        if (
            diagnostic["total"] != 1
            or len(diagnostic["details"]) != 1
            or diagnostic["details"][0]["vendor_code"] != (1044 if privilege else 1054)
            or diagnostic["details"][0]["severity"] != "Error"
        ):
            raise ValueError("server error diagnostic loss")


def check_case(case: dict[str, Any], target: str, generation: Any = None) -> None:
    case_id = case.get("id")
    observations = case.get("observations", [])
    if case_id in emission.VARIANTS:
        check_emission_case(case, target, generation)
    elif case_id == emission.CONSOLE_CASE:
        check_console_case(case, target, generation)
    elif case_id in SLICE2_CASE_IDS[:3]:
        if len(observations) != 1:
            raise ValueError("wrong observation denominator")
        statement, params = (
            (legacy_sql(target), ())
            if case_id == "A_legacy"
            else control(target, case_id)
        )
        observation = observations[0]
        check_identity(observation, target, "query", prepared=case_id == "C_parameters")
        if observation.get("sql") != statement:
            raise ValueError("submitted SQL substitution")
        expected_params = (
            []
            if not params
            else [_integer("9007199254740993"), _text(TEXT)]
            + ([_integer("9007199254740993")] if target == "mysql" else [])
        )
        if observation.get("parameters") != expected_params:
            raise ValueError("submitted parameter substitution")
        if case_id == "C_parameters" and observation.get("api") != (
            "psycopg.RawCursor" if target == "postgres" else API
        ):
            raise ValueError("wrong native parameter cursor")
        check_rows(observation, case_id, target)
    elif case_id == "Q_native_lifecycle":
        if (
            set(case)
            != {"id", "observations", "recovery", "session_before", "session_after"}
            or len(observations) != (5 if target == "postgres" else 8)
            or case.get("recovery") != "success"
            or type(case.get("session_before")) is not int
            or case["session_before"] <= 0
            or case["session_before"] != case.get("session_after")
        ):
            raise ValueError("native lifecycle denominator/session")
        sql = [
            "SELECT 1 AS v",
            "SELECT CAST($1 AS integer)"
            if target == "postgres"
            else "DO JSON_EXTRACT(?, '$')",
            "SELECT 2 AS v",
            "CREATE TABLE IF NOT EXISTS phase66_rows (id BIGINT NOT NULL)"
            if target == "postgres"
            else "INSERT IGNORE INTO phase66_diagnostic_rows VALUES ('abcdef')",
            "SELECT id FROM phase66_rows WHERE 1=0",
        ] + (
            ["SELECT ? AS v", "SELECT JSON_EXTRACT(?, '$')", "SELECT 3 AS v"]
            if target == "mysql"
            else []
        )
        if [o["sql"] for o in observations] != sql or [
            o["parameters"] for o in observations
        ] != [[], [_text("{")], [], [], []] + (
            [[], [_text("{")], []] if target == "mysql" else []
        ):
            raise ValueError("native lifecycle SQL/value substitution")
        for i in (0, 2, 4):
            check_complete(observations[i])
            check_identity(observations[i], target, "query")
        if (
            observations[0]["rows"] != [[_integer("1")]]
            or observations[2]["rows"] != [[_integer("2")]]
            or observations[4]["rows"] != []
            or observations[4]["metadata"][0][:2]
            != ["id", 20 if target == "postgres" else 8]
        ):
            raise ValueError("native recovery/empty result")
        failed = observations[1]
        check_identity(failed, target, "query", prepared=True)
        errors = failed["failures"]
        if (
            failed["status"] != "failed"
            or failed["execute"] != "failed"
            or failed["close"] != "success"
            or failed["diagnostics"]["complete"] is not True
            or len(errors) != 1
            or errors[0]["stage"] != "execute"
            or errors[0]["sqlstate"] != ("22P02" if target == "postgres" else "22032")
            or target == "mysql"
            and errors[0]["vendor_code"] != 3141
        ):
            raise ValueError("native allocated execution error")
        if target == "mysql" and (
            failed["diagnostics"]["total"] != 1
            or failed["diagnostics"]["details"][0]["vendor_code"] != 3141
        ):
            raise ValueError("native execution error diagnostics")
        warning = observations[3]
        check_complete(warning)
        check_identity(warning, target, "fixture_manager", prepared=target == "mysql")
        if (
            warning["fetch"] != "not_applicable"
            or len(warning["diagnostics"]["details"]) != 1
            or (
                warning["diagnostics"]["details"][0]["sqlstate"] != "42P07"
                if target == "postgres"
                else warning["diagnostics"]["details"][0]["vendor_code"] != 1265
            )
        ):
            raise ValueError("native warning/no-result loss")
        if target == "mysql":
            mismatch = observations[5]
            check_identity(mismatch, target, "query")
            if (
                mismatch["status"] != "failed"
                or mismatch["execute"] != "not_started"
                or len(mismatch["failures"]) != 1
                or mismatch["failures"][0]["stage"] != "parameter_count"
                or mismatch["failures"][0]["kind"] != "NATIVE_PARAMETER_COUNT"
            ):
                raise ValueError("empty-vector native arity guard")
            late = observations[6]
            check_identity(late, target, "query", prepared=True)
            if (
                late["status"] != "failed"
                or late["execute"] != "success"
                or late["fetch"] != "failed"
                or late["close"] != "success"
                or len(late["failures"]) != 1
                or late["failures"][0]["stage"] != "fetch"
                or late["failures"][0]["sqlstate"] != "22032"
                or late["failures"][0]["vendor_code"] != 3141
                or late["diagnostics"]["complete"] is not True
                or late["diagnostics"]["total"] != 1
                or late["diagnostics"]["details"][0]["vendor_code"] != 3141
            ):
                raise ValueError("native fetch error/diagnostic loss")
            check_complete(observations[7])
            check_identity(observations[7], target, "query")
            if observations[7]["rows"] != [[_integer("3")]]:
                raise ValueError("native recovery after fetch failure")
    elif case_id == "D_diagnostics":
        if len(observations) != (2 if target == "postgres" else 3):
            raise ValueError("wrong diagnostic control denominator")
        first, empty = observations[:2]
        check_identity(first, target, "fixture_manager")
        check_identity(empty, target, "query")
        statement = (
            "CREATE TABLE IF NOT EXISTS phase66_rows (id BIGINT NOT NULL)"
            if target == "postgres"
            else "INSERT IGNORE INTO phase66_diagnostic_rows VALUES ('abcdef')"
        )
        if (
            first.get("sql") != statement
            or empty.get("sql") != "SELECT 1 AS v"
            or any(observation.get("parameters") != [] for observation in observations)
        ):
            raise ValueError("diagnostic statement or parameter substitution")
        check_complete(first)
        check_complete(empty)
        if empty["rows"] != [[_integer("1")]]:
            raise ValueError("diagnostic success control lost its row")
        details = first["diagnostics"]["details"]
        if len(details) != 1 or empty["diagnostics"]["details"] != []:
            raise ValueError("lost or unexpected diagnostic")
        if target == "postgres":
            if (
                first["diagnostics"]["total"] is not None
                or details[0]["sqlstate"] != "42P07"
                or details[0]["severity"] != "NOTICE"
            ):
                raise ValueError("wrong PostgreSQL notice")
        else:
            settings = case.get("settings", [])
            if [item.get("sql") for item in settings] != [
                "SET SESSION max_error_count=0",
                "SET SESSION max_error_count=64",
            ]:
                raise ValueError("diagnostic control setting evidence missing")
            for item in settings:
                check_complete(item)
                check_identity(item, target, "fixture_manager")
                if item["parameters"] != []:
                    raise ValueError("diagnostic setting parameter substitution")
            if first["diagnostics"]["total"] != 1 or details[0]["vendor_code"] != 1265:
                raise ValueError("wrong MySQL fixture warning")
            truncated = observations[2]
            check_identity(truncated, target, "fixture_manager")
            if truncated.get("sql") != statement:
                raise ValueError("truncation statement substitution")
            if (
                truncated.get("status") != "failed"
                or truncated["diagnostics"]
                != {
                    "protocol": "mysql_warnings",
                    "total": 1,
                    "details": [],
                    "complete": False,
                }
                or truncated.get("close") != "success"
                or [f.get("kind") for f in truncated.get("failures", [])]
                != ["DIAGNOSTICS_INCOMPLETE"]
            ):
                raise ValueError("truncation cannot be complete success")
    elif case_id in {"E_recovery", "F_privilege_cleanup"}:
        if len(observations) != 3:
            raise ValueError("wrong success-failure-success denominator")
        for observation in observations:
            check_identity(observation, target, "query")
        error_sql = (
            (
                "CREATE TABLE public.phase66_denied (id BIGINT)"
                if target == "postgres"
                else "CREATE DATABASE phase66_denied"
            )
            if case_id == "F_privilege_cleanup"
            else (
                "SELECT 1/0"
                if target == "postgres"
                else "SELECT missing_column FROM phase66_rows"
            )
        )
        if [observation.get("sql") for observation in observations] != [
            "SELECT 1 AS v",
            error_sql,
            "SELECT 2 AS v",
        ] or any(observation.get("parameters") != [] for observation in observations):
            raise ValueError("recovery statement or parameter substitution")
        check_complete(observations[0])
        check_server_error(
            observations[1], target, privilege=case_id == "F_privilege_cleanup"
        )
        check_complete(observations[2])
        if observations[0]["rows"] != [[_integer("1")]] or observations[2]["rows"] != [
            [_integer("2")]
        ]:
            raise ValueError("recovery control result mismatch")
        if (
            case.get("recovery") != "success"
            or case.get("session_before") != case.get("session_after")
            or type(case.get("session_before")) is not int
            or case.get("session_before", 0) <= 0
        ):
            raise ValueError("reconnection or failed recovery")
        if case_id == "E_recovery":
            begin = case.get("begin", {})
            check_complete(begin)
            check_identity(begin, target, "query", transaction_control=True)
            if begin["sql"] != "BEGIN" or begin["parameters"] != []:
                raise ValueError("transaction start evidence missing")
            expected_states = (3, 0) if target == "postgres" else (True, False)
            actual_states = (
                case.get("state_after_failure"),
                case.get("state_after_recovery"),
            )
            if actual_states != expected_states or any(
                type(actual) is not type(expected)
                for actual, expected in zip(actual_states, expected_states, strict=True)
            ):
                raise ValueError("transaction recovery was not observed")
        if (
            case_id == "F_privilege_cleanup"
            and case.get("privileges_verified") is not True
        ):
            raise ValueError("query privilege evidence missing")
    else:
        raise ValueError("unknown case")


# Phase70 S04r: the native oracle of each position variant of
# Q_query_parameters over the four published emission rows (id = BIG, BIG, 0,
# 1; text = "trail 😀  " x2, "A", "a "), stated by hand from those rows, the
# variant's binding (emission.PARAMETER_BINDINGS) and the published rules.
PARAMETER_POSITION_EXPECTED = {
    # k = id gives groups {BIG: 2 rows, 0, 1}; only c > 1 survives. A NULL bound
    # to `high` makes every s NULL: count 0, avg and max NULL.
    "grouped_null_high": [
        [_integer(BIG_TEXT), _integer("2"), _integer("0"), NULL, NULL]
    ],
    # s = id; avg casts each BIG to binary64 first (2^53, ties to even).
    "grouped_value_high": [
        [
            _integer(BIG_TEXT),
            _integer("2"),
            _integer("2"),
            _float(float(BIG)),
            _integer(BIG_TEXT),
        ]
    ],
    # low 0 collapses every row into one group (k = 0), and c > 0 keeps it.
    "grouped_zero_collapse": [
        [_integer("0"), _integer("4"), _integer("0"), NULL, NULL]
    ],
    # "a" is in "trail 😀  " (twice) and "a ", not in "A"; row_number over id
    # numbers 1, BIG, BIG as 1, 2, 3 and QUALIFY keeps r <= 2; ORDER BY id * 1.
    "result_contains_a": [
        [_integer("1"), _integer("1"), _text("a"), _integer("1")],
        [_integer(BIG_TEXT), _integer(BIG_TEXT), _text("a"), _integer("2")],
    ],
    # contains(text, NULL) is UNKNOWN for every row.
    "result_null_label": [],
}
# Output labels and logical tags of each position body.
PARAMETER_POSITION_COLUMNS = {
    "grouped": (("k", "Int"), ("c", "Int"), ("n", "Int"), ("a", "Float"), ("m", "Int")),
    "result": (("id", "Int"), ("s", "Int"), ("u", "Text"), ("r", "Int")),
}

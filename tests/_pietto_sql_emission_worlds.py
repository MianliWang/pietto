"""Witness worlds of the SQL emission owners: numeric, S03, G1, G7, S03N and E4B."""

from __future__ import annotations

from copy import deepcopy
import json
import re
from typing import Any

from _pietto_sql_emission import (
    compile_case,
    encoded,
    FINITE_FLOAT,
    fixture,
    FLOAT_STORAGE,
    parameterized_fixture,
)


# Phase77 S01/S02: one source over the native qualification's carriers: `a`
# and `b` nullable BIGINT over all of signed 64 bits, `k` a non-null INT
# (PostgreSQL integer) group key, `id` and `n` non-null BIGINT and `c` a
# nullable INT.
NUMERIC_HEADER = """shape Row:
    id: Int
    a: Int | None
    b: Int | None
    k: Int
    n: Int
    c: Int | None
source rows: Row = {target}.table("opaque.locator.not.sql")
"""


def numeric_world(
    directory, target, body, policy="preserve_literals", *, smallint=False
):
    """``body`` over NUMERIC_HEADER's source, with exact identifier case and
    the native parameter protocol; a dict ``body`` maps module paths to their
    text, main.pietto's after the header. ``smallint`` stores `c` as a
    SMALLINT (MC G1's X1)."""
    return _numeric_case(directory, target, body, policy, smallint, NUMERIC_HEADER)


def _numeric_case(directory, target, body, policy, smallint, header, texts=(), more=()):
    """numeric_world's project under ``header``, its contract's fields
    followed by one of each (name, nullable, representation) of ``texts``.
    ``more`` adds sources as (source, relation, fields), each field (name,
    "wide", "narrow" or "small"), a non-null BIGINT, INT or SMALLINT over
    its whole range, or (name, kind, nullable, minimum), its range from
    ``minimum`` when that is not None; with it the contract binds only the
    sources that the body names."""
    contract = json.loads(fixture(target)["contract"])
    contract["environment"] += [
        {
            "key": "identifier_case",
            "scope": "statement",
            "value": "quoted_exact"
            if target == "postgres"
            else "lower_case_table_names=0",
        },
        {
            "key": "parameter_protocol",
            "scope": "statement",
            "value": "postgres_extended" if target == "postgres" else "mysql_prepared",
        },
    ]
    wide, narrow, small = (
        ("pg_int8", "pg_int4", "pg_int2")
        if target == "postgres"
        else ("my_bigint", "my_int", "my_smallint")
    )
    ranges = {
        kind: {
            "kind": "int_range",
            "min": str(-(1 << bits)),
            "max": str((1 << bits) - 1),
        }
        for kind, bits in ((wide, 63), (narrow, 31), (small, 15))
    }
    contract["sources"][0]["fields"] = [
        {
            "ordinal": ordinal,
            "name": name,
            "column": column,
            "representation": {
                "storage": {"kind": kind},
                "nullable": nullable,
                "domain": ranges[kind],
            },
        }
        for ordinal, (name, column, kind, nullable) in enumerate(
            (
                ("id", "id", wide, False),
                ("a", "left_value", wide, True),
                ("b", "right_value", wide, True),
                ("k", "group_key", narrow, False),
                ("n", "nn", wide, False),
                ("c", "narrow", small if smallint else narrow, True),
            )
        )
    ]
    for name, nullable, representation in texts:
        contract["sources"][0]["fields"].append(
            {
                "ordinal": len(contract["sources"][0]["fields"]),
                "name": name,
                "column": name,
                "representation": {"nullable": nullable, **representation},
            }
        )
    files = dict(body) if type(body) is dict else {"main.pietto": body}
    template = contract["sources"][0]
    carriers = {"wide": wide, "narrow": narrow, "small": small}
    for source, relation, fields in more:
        contract["sources"].append(
            {
                **template,
                "selector": {**template["selector"], "name": source},
                "relation": {**template["relation"], "name": relation},
                "fields": [
                    {
                        "ordinal": ordinal,
                        "name": name,
                        "column": name,
                        "representation": {
                            "storage": {"kind": carriers[kind]},
                            "nullable": bool(rest and rest[0]),
                            "domain": {
                                **ranges[carriers[kind]],
                                **(
                                    {"min": rest[1]}
                                    if rest[1:] and rest[1] is not None
                                    else {}
                                ),
                            },
                        },
                    }
                    for ordinal, (name, kind, *rest) in enumerate(fields)
                ],
            }
        )
    if more:
        text = "\n".join(files.values())
        contract["sources"] = [
            source
            for source in contract["sources"]
            if re.search(r"\b%s\b" % source["selector"]["name"], text)
        ]
    files["main.pietto"] = header.format(target=target) + files.get("main.pietto", "")
    return compile_case(directory, files, encoded(contract).decode(), policy)


# MC G1 (Carrier): the fourteen forms of the G1 list's preregistration over
# NUMERIC_HEADER's source, each a `sum` of a non-null BIGINT field (N), of an
# INT field (I) or of a `let` name that points to one field (L), in an S02
# cell otherwise.
G1_FORMS = {
    "N1": "query result:\n    from rows\n    select:\n        total = sum(n)\n",
    "N2": "query result:\n    from rows\n    group by k\n    select:\n        k\n        total = sum(n)\n",
    "N3": "query result:\n    from rows\n    where id > 3\n    select:\n        total = sum(n)\n",
    "N4": "query result:\n    from rows\n    group by k\n    select:\n        k\n        x = sum(a)\n        y = sum(n)\n        m = count(c)\n        lo = min(n)\n",
    "I1": "query result:\n    from rows\n    select:\n        total = sum(c)\n",
    "I2": "query result:\n    from rows\n    group by k\n    select:\n        k\n        total = sum(c)\n",
    "I3": "query result:\n    from rows\n    select:\n        total = sum(k)\n",
    "I4": "query result:\n    from rows\n    group by n\n    select:\n        n\n        total = sum(k)\n",
    "I5": "query result:\n    from rows\n    group by k\n    select:\n        k\n        x = sum(c)\n        y = sum(n)\n",
    "I6": "query result:\n    from rows\n    where id > 3\n    group by k\n    select:\n        x = sum(c)\n        y = sum(n)\n        m = count(n)\n        lo = min(c)\n",
    "L1": "query result:\n    from rows\n    let t = a\n    group by k\n    select:\n        k\n        total = sum(t)\n",
    "L2": "query result:\n    from rows\n    let t = n\n    select:\n        s = sum(t)\n",
    "L3": "query result:\n    from rows\n    let t = n\n    let u = c\n    group by k\n    select:\n        k\n        x = sum(t)\n        y = sum(u)\n",
    "L4": "query result:\n    from rows\n    let t = k\n    where id > 3\n    group by n\n    select:\n        g = n\n        x = sum(t)\n        y = sum(c)\n",
}


_G2_GROUPED = "query result:\n    from rows\n    group by k\n    select:\n        k\n        x = sum(n)\n"


# Phase77 S03: the two sources of the native qualification's sum forms, in its
# own carriers: BIGINT `id`, `amount`, `nn`, `order_id`, `qty` (`amount` and
# `qty` nullable), an INT group key `customer` and a nullable 0/1 Bool `flag`.
S03_HEADER = """shape Order:
    id: Int
    customer: Int
    amount: Int | None
    nn: Int
    flag: Bool | None
    order_key = unique(id)
shape Item:
    id: Int
    order_id: Int
    qty: Int | None
    item_key = unique(id)
source orders: Order = {target}.table("orders")
source items: Item = {target}.table("items")
"""
_S03_FIELDS = {
    "orders": (
        ("id", "wide", False),
        ("customer", "narrow", False),
        ("amount", "wide", True),
        ("nn", "wide", False),
        ("flag", "bool", True),
    ),
    "items": (
        ("id", "wide", False),
        ("order_id", "wide", False),
        ("qty", "wide", True),
    ),
}


def s03_world(
    directory, target, body, policy="preserve_literals", names=None, extra=None
):
    """``body`` over S03_HEADER, its contract binding the sources the body
    names, with exact identifier case and the native parameter protocol;
    ``names`` renames identifiers (whole words) in the header, the body and
    the contract's selectors and fields alike, and ``extra`` adds fields to
    a source, as {source: (field, ...)}, each a name, a nullable BIGINT
    after the source's own fields, or (name, kind, nullable, before), kind
    one of _S03_FIELDS' or "float" (a finite DOUBLE) and ``before`` None or
    the field it is declared before. A dict ``body`` maps module paths to
    their text, main.pietto's after the header."""
    names, extra = names or {}, extra or {}
    header = S03_HEADER
    layout = {source: list(fields) for source, fields in _S03_FIELDS.items()}

    def line(name, kind, nullable):
        return "    %s: %s%s\n" % (
            name,
            {"bool": "Bool", "float": "Float"}.get(kind, "Int"),
            " | None" if nullable else "",
        )

    for source, fields in layout.items():
        for entry in extra.get(source, ()):
            name, kind, nullable, before = (
                (entry, "wide", True, None) if type(entry) is str else entry
            )
            added = (name, kind, nullable)
            if before is None:
                old, new = line(*fields[-1]), line(*fields[-1]) + line(*added)
                fields.append(added)
            else:
                (anchor,) = [field for field in fields if field[0] == before]
                old, new = line(*anchor), line(*added) + line(*anchor)
                fields.insert(fields.index(anchor), added)
            assert header.count(old) == 1, old
            header = header.replace(old, new)

    def renamed(text):
        return (
            re.sub(
                r"\b(%s)\b" % "|".join(map(re.escape, names)),
                lambda match: names[match[0]],
                text,
            )
            if names
            else text
        )

    files = dict(body) if type(body) is dict else {"main.pietto": body}
    text = "\n".join(files.values())
    contract = json.loads(fixture(target)["contract"])
    contract["environment"] += [
        {
            "key": "identifier_case",
            "scope": "statement",
            "value": "quoted_exact"
            if target == "postgres"
            else "lower_case_table_names=0",
        },
        {
            "key": "parameter_protocol",
            "scope": "statement",
            "value": "postgres_extended" if target == "postgres" else "mysql_prepared",
        },
    ]
    storage = {
        "wide": ("pg_int8" if target == "postgres" else "my_bigint", 63),
        "narrow": ("pg_int4" if target == "postgres" else "my_int", 31),
        "bool": ("pg_bool" if target == "postgres" else "my_bool01", None),
        "float": (FLOAT_STORAGE[target], None),
    }
    template = contract["sources"][0]
    contract["sources"] = [
        {
            **template,
            "selector": {**template["selector"], "name": renamed(source)},
            "relation": {**template["relation"], "name": "s03 " + source},
            "fields": [
                {
                    "ordinal": ordinal,
                    "name": renamed(name),
                    "column": name,
                    "representation": {
                        "storage": {"kind": storage[kind][0]},
                        "nullable": nullable,
                        "domain": {"kind": "bool01"}
                        if kind == "bool"
                        else FINITE_FLOAT
                        if kind == "float"
                        else {
                            "kind": "int_range",
                            "min": str(-(1 << storage[kind][1])),
                            "max": str((1 << storage[kind][1]) - 1),
                        },
                    },
                }
                for ordinal, (name, kind, nullable) in enumerate(fields)
            ],
        }
        for source, fields in layout.items()
        if re.search(r"\b%s\b" % source, text)
    ]
    files["main.pietto"] = renamed(
        header.format(target=target) + files.get("main.pietto", "")
    )
    return compile_case(
        directory,
        {
            path: renamed(content) if path != "main.pietto" else content
            for path, content in files.items()
        },
        encoded(contract).decode(),
        policy,
    )


# The nine paired forms (the qualification pack's forms.json, PREREG Forms)
# and the SQL each emits, also the candidate emission experiment's source.
S03_FORMS = {
    "C1": "query result:\n    from orders\n    group by customer\n    select:\n        customer\n        paid = sum(o.amount for o in group if o.flag)\n",
    "C2": "query result:\n    from orders\n    select:\n        x = sum(o.amount for o in group if not o.flag)\n        y = sum(o.amount for o in group if o.flag is None)\n",
    "C3": "query result:\n    from orders\n    select:\n        z = sum(o.amount for o in group if o.id > 3)\n",
    "C4": "query result:\n    from orders\n    group by customer\n    select:\n        customer\n        t = sum(o.nn for o in group if o.flag)\n",
    "J1": "query result:\n    from items\n    let o = orders\n    inner join o on o.id == items.order_id\n    group by o.customer\n    select:\n        customer = o.customer\n        qty = sum(items.qty)\n",
    "J2": "query result:\n    from orders\n    let i = items\n    left join i on i.order_id == orders.id\n    group by orders.id\n    select:\n        id = orders.id\n        qty = sum(i.qty)\n",
    "J3": "query result:\n    from orders\n    let i = items\n    left join i on i.order_id == orders.id\n    group by orders.id, orders.customer\n    select:\n        id = orders.id\n        customer = orders.customer\n        qty = sum(i.qty)\n",
    "T1": "query per_order:\n    from orders\n    let i = items\n    left join i on i.order_id == orders.id\n    group by orders.id, orders.customer, orders.amount\n    select:\n        id = orders.id\n        customer = orders.customer\n        amount = orders.amount\n        lines = count(i.id)\nquery result:\n    from per_order\n    group by customer\n    select:\n        customer\n        revenue = sum(amount)\n        lines = sum(lines)\n",
    "T2": "query per_order:\n    from orders\n    let i = items\n    left join i on i.order_id == orders.id\n    group by orders.id, orders.customer\n    select:\n        id = orders.id\n        customer = orders.customer\n        qty = sum(i.qty)\nquery result:\n    from per_order\n    group by customer\n    select:\n        customer\n        qty = sum(qty)\n",
}
# Other spellings of a form, names, aliases and SELECT item order aside, and
# subsets of its items with one sum at least, with the form each is; C3 over
# 0 and over the largest Int (S03_FORM_SQL pins both families' bytes).
S03_SPELLINGS = {
    "c1_table": ("C1", S03_FORMS["C1"].replace("query result", "table result")),
    "c1_sum_only": (
        "C1",
        S03_FORMS["C1"].replace("        customer\n        paid", "        paid"),
    ),
    "c1_key_alias": (
        "C1",
        S03_FORMS["C1"].replace(
            "        customer\n        paid", "        c = customer\n        paid"
        ),
    ),
    "c1_reordered": (
        "C1",
        "query result:\n    from orders\n    group by customer\n    select:\n        paid = sum(o.amount for o in group if o.flag)\n        customer\n",
    ),
    "c2_none_only": (
        "C2",
        "query result:\n    from orders\n    select:\n        y = sum(o.amount for o in group if o.flag is None)\n",
    ),
    "c3_zero": ("C3", S03_FORMS["C3"].replace("> 3", "> 0")),
    "c3_largest": ("C3", S03_FORMS["C3"].replace("> 3", "> 9223372036854775807")),
    "j1_sum_only": (
        "J1",
        S03_FORMS["J1"].replace("        customer = o.customer\n", ""),
    ),
    "j3_reordered": (
        "J3",
        "query result:\n    from orders\n    let i = items\n    left join i on i.order_id == orders.id\n    group by orders.id, orders.customer\n    select:\n        qty = sum(i.qty)\n        customer = orders.customer\n        id = orders.id\n",
    ),
    "t1_revenue_only": (
        "T1",
        S03_FORMS["T1"]
        .replace("        lines = sum(lines)\n", "")
        .replace("        customer\n        revenue", "        revenue"),
    ),
    "t2_table": ("T2", S03_FORMS["T2"].replace("query per_order", "table per_order")),
}
# Relations and fields renamed (whole words) for s03_world.
S03_RENAMES = {
    "orders": "sales",
    "items": "lines_",
    "customer": "buyer",
    "amount": "total",
    "qty": "units",
    "flag": "paid_flag",
}
# Shapes outside the forms: the pack's 19 controls (forms.json) and others,
# each keeping main's MySQL blockers (S03_REFUSAL_BLOCKERS) under both
# policies, but the JOIN ones that MC G6 opens, which left for G6_S03_CELLS,
# the eleven that MC G7 opens, its cells (G7_CELLS) or forms, and the
# neighbours that MC s03n opens, its forms (S03N_FORMS) and spellings. An
# imported source and a relation alias also leave the compiled records and
# pure document of a form.
S03_REFUSALS = {
    "ctl_c_other_operator": "query result:\n    from orders\n    select:\n        z = sum(o.amount for o in group if o.id >= 3)\n",
    "ctl_c_test_on_int_isnone": "query result:\n    from orders\n    select:\n        x = sum(o.amount for o in group if not o.flag)\n        y = sum(o.amount for o in group if o.amount is None)\n",
    "c1_beside_composed": S03_FORMS["C1"] + "        extra = sum(amount) + 1\n",
}
# The SQL of each form (and of C3 over 0 and over the largest Int), PostgreSQL's
# main's own.
S03_FORM_SQL = {
    ("C1", "postgres"): (
        'WITH "p0" ("c0", "c1") AS (SELECT "s0"."customer" AS "c0", COALESCE(CAST(SUM(CASE WHEN "s0"."flag" THEN CAST("s0"."amount" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c1" FROM "public"."s03 orders" AS "s0" GROUP BY "s0"."customer") SELECT "t1"."c0" AS "customer", "t1"."c1" AS "paid" FROM "p0" AS "t1"'
    ),
    ("C1", "mysql"): (
        "WITH `p0` (`c0`, `c1`) AS (SELECT `s0`.`customer` AS `c0`, COALESCE(CASE WHEN SUM(CASE WHEN `s0`.`flag` THEN `s0`.`amount` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN `s0`.`flag` THEN `s0`.`amount` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN `s0`.`flag` THEN `s0`.`amount` END) AS SIGNED) END, 0) AS `c1` FROM `phase66`.`s03 orders` AS `s0` GROUP BY `s0`.`customer`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t1`.`c0` AS `customer`, `t1`.`c1` AS `paid` FROM `p0` AS `t1`"
    ),
    ("C2", "postgres"): (
        'WITH "p0" ("c0", "c1") AS (SELECT COALESCE(CAST(SUM(CASE WHEN (NOT "s0"."flag") THEN CAST("s0"."amount" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c0", COALESCE(CAST(SUM(CASE WHEN ("s0"."flag" IS NULL) THEN CAST("s0"."amount" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c1" FROM "public"."s03 orders" AS "s0") SELECT "t1"."c0" AS "x", "t1"."c1" AS "y" FROM "p0" AS "t1"'
    ),
    ("C2", "mysql"): (
        "WITH `p0` (`c0`, `c1`) AS (SELECT COALESCE(CASE WHEN SUM(CASE WHEN (NOT `s0`.`flag`) THEN `s0`.`amount` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN (NOT `s0`.`flag`) THEN `s0`.`amount` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN (NOT `s0`.`flag`) THEN `s0`.`amount` END) AS SIGNED) END, 0) AS `c0`, COALESCE(CASE WHEN SUM(CASE WHEN (`s0`.`flag` IS NULL) THEN `s0`.`amount` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN (`s0`.`flag` IS NULL) THEN `s0`.`amount` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN (`s0`.`flag` IS NULL) THEN `s0`.`amount` END) AS SIGNED) END, 0) AS `c1` FROM `phase66`.`s03 orders` AS `s0`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t1`.`c0` AS `x`, `t1`.`c1` AS `y` FROM `p0` AS `t1`"
    ),
    ("C3", "postgres"): (
        'WITH "p0" ("c0") AS (SELECT COALESCE(CAST(SUM(CASE WHEN ("s0"."id" > CAST(3 AS pg_catalog.int8)) THEN CAST("s0"."amount" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c0" FROM "public"."s03 orders" AS "s0") SELECT "t1"."c0" AS "z" FROM "p0" AS "t1"'
    ),
    ("C3", "mysql"): (
        "WITH `p0` (`c0`) AS (SELECT COALESCE(CASE WHEN SUM(CASE WHEN (`s0`.`id` > CAST(3 AS SIGNED)) THEN `s0`.`amount` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN (`s0`.`id` > CAST(3 AS SIGNED)) THEN `s0`.`amount` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN (`s0`.`id` > CAST(3 AS SIGNED)) THEN `s0`.`amount` END) AS SIGNED) END, 0) AS `c0` FROM `phase66`.`s03 orders` AS `s0`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t1`.`c0` AS `z` FROM `p0` AS `t1`"
    ),
    ("C4", "postgres"): (
        'WITH "p0" ("c0", "c1") AS (SELECT "s0"."customer" AS "c0", COALESCE(CAST(SUM(CASE WHEN "s0"."flag" THEN CAST("s0"."nn" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c1" FROM "public"."s03 orders" AS "s0" GROUP BY "s0"."customer") SELECT "t1"."c0" AS "customer", "t1"."c1" AS "t" FROM "p0" AS "t1"'
    ),
    ("C4", "mysql"): (
        "WITH `p0` (`c0`, `c1`) AS (SELECT `s0`.`customer` AS `c0`, COALESCE(CASE WHEN SUM(CASE WHEN `s0`.`flag` THEN `s0`.`nn` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN `s0`.`flag` THEN `s0`.`nn` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN `s0`.`flag` THEN `s0`.`nn` END) AS SIGNED) END, 0) AS `c1` FROM `phase66`.`s03 orders` AS `s0` GROUP BY `s0`.`customer`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t1`.`c0` AS `customer`, `t1`.`c1` AS `t` FROM `p0` AS `t1`"
    ),
    ("J1", "postgres"): (
        'WITH "p0" ("c0", "c1", "c2", "c3", "c4", "c5", "c6", "c7") AS (SELECT "m0"."id" AS "c0", "m0"."order_id" AS "c1", "m0"."qty" AS "c2", "m1"."id" AS "c3", "m1"."customer" AS "c4", "m1"."amount" AS "c5", "m1"."nn" AS "c6", "m1"."flag" AS "c7" FROM "public"."s03 items" AS "m0" INNER JOIN "public"."s03 orders" AS "m1" ON ("m1"."id" = "m0"."order_id")), "p1" ("c0", "c1") AS (SELECT "t0"."c4" AS "c0", CAST(SUM(CAST("t0"."c2" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c1" FROM "p0" AS "t0" GROUP BY "t0"."c4") SELECT "t1"."c0" AS "customer", "t1"."c1" AS "qty" FROM "p1" AS "t1"'
    ),
    ("J1", "mysql"): (
        "WITH `p0` (`c0`, `c1`, `c2`, `c3`, `c4`, `c5`, `c6`, `c7`) AS (SELECT `m0`.`id` AS `c0`, `m0`.`order_id` AS `c1`, `m0`.`qty` AS `c2`, `m1`.`id` AS `c3`, `m1`.`customer` AS `c4`, `m1`.`amount` AS `c5`, `m1`.`nn` AS `c6`, `m1`.`flag` AS `c7` FROM `phase66`.`s03 items` AS `m0` INNER JOIN `phase66`.`s03 orders` AS `m1` ON (`m1`.`id` = `m0`.`order_id`)), `p1` (`c0`, `c1`) AS (SELECT `t0`.`c4` AS `c0`, CASE WHEN SUM(`t0`.`c2`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`t0`.`c2`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`t0`.`c2`) AS SIGNED) END AS `c1` FROM `p0` AS `t0` GROUP BY `t0`.`c4`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t1`.`c0` AS `customer`, `t1`.`c1` AS `qty` FROM `p1` AS `t1`"
    ),
    ("J2", "postgres"): (
        'WITH "p0" ("c0", "c1", "c2", "c3", "c4", "c5", "c6", "c7") AS (SELECT "m0"."id" AS "c0", "m0"."customer" AS "c1", "m0"."amount" AS "c2", "m0"."nn" AS "c3", "m0"."flag" AS "c4", "m1"."id" AS "c5", "m1"."order_id" AS "c6", "m1"."qty" AS "c7" FROM "public"."s03 orders" AS "m0" LEFT JOIN "public"."s03 items" AS "m1" ON ("m1"."order_id" = "m0"."id")), "p1" ("c0", "c1") AS (SELECT "t0"."c0" AS "c0", CAST(SUM(CAST("t0"."c7" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c1" FROM "p0" AS "t0" GROUP BY "t0"."c0") SELECT "t1"."c0" AS "id", "t1"."c1" AS "qty" FROM "p1" AS "t1"'
    ),
    ("J2", "mysql"): (
        "WITH `p0` (`c0`, `c1`, `c2`, `c3`, `c4`, `c5`, `c6`, `c7`) AS (SELECT `m0`.`id` AS `c0`, `m0`.`customer` AS `c1`, `m0`.`amount` AS `c2`, `m0`.`nn` AS `c3`, `m0`.`flag` AS `c4`, `m1`.`id` AS `c5`, `m1`.`order_id` AS `c6`, `m1`.`qty` AS `c7` FROM `phase66`.`s03 orders` AS `m0` LEFT JOIN `phase66`.`s03 items` AS `m1` ON (`m1`.`order_id` = `m0`.`id`)), `p1` (`c0`, `c1`) AS (SELECT `t0`.`c0` AS `c0`, CASE WHEN SUM(`t0`.`c7`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`t0`.`c7`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`t0`.`c7`) AS SIGNED) END AS `c1` FROM `p0` AS `t0` GROUP BY `t0`.`c0`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t1`.`c0` AS `id`, `t1`.`c1` AS `qty` FROM `p1` AS `t1`"
    ),
    ("J3", "postgres"): (
        'WITH "p0" ("c0", "c1", "c2", "c3", "c4", "c5", "c6", "c7") AS (SELECT "m0"."id" AS "c0", "m0"."customer" AS "c1", "m0"."amount" AS "c2", "m0"."nn" AS "c3", "m0"."flag" AS "c4", "m1"."id" AS "c5", "m1"."order_id" AS "c6", "m1"."qty" AS "c7" FROM "public"."s03 orders" AS "m0" LEFT JOIN "public"."s03 items" AS "m1" ON ("m1"."order_id" = "m0"."id")), "p1" ("c0", "c1", "c2") AS (SELECT "t0"."c0" AS "c0", "t0"."c1" AS "c1", CAST(SUM(CAST("t0"."c7" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c2" FROM "p0" AS "t0" GROUP BY "t0"."c0", "t0"."c1") SELECT "t1"."c0" AS "id", "t1"."c1" AS "customer", "t1"."c2" AS "qty" FROM "p1" AS "t1"'
    ),
    ("J3", "mysql"): (
        "WITH `p0` (`c0`, `c1`, `c2`, `c3`, `c4`, `c5`, `c6`, `c7`) AS (SELECT `m0`.`id` AS `c0`, `m0`.`customer` AS `c1`, `m0`.`amount` AS `c2`, `m0`.`nn` AS `c3`, `m0`.`flag` AS `c4`, `m1`.`id` AS `c5`, `m1`.`order_id` AS `c6`, `m1`.`qty` AS `c7` FROM `phase66`.`s03 orders` AS `m0` LEFT JOIN `phase66`.`s03 items` AS `m1` ON (`m1`.`order_id` = `m0`.`id`)), `p1` (`c0`, `c1`, `c2`) AS (SELECT `t0`.`c0` AS `c0`, `t0`.`c1` AS `c1`, CASE WHEN SUM(`t0`.`c7`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`t0`.`c7`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`t0`.`c7`) AS SIGNED) END AS `c2` FROM `p0` AS `t0` GROUP BY `t0`.`c0`, `t0`.`c1`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t1`.`c0` AS `id`, `t1`.`c1` AS `customer`, `t1`.`c2` AS `qty` FROM `p1` AS `t1`"
    ),
    ("T1", "postgres"): (
        'WITH "p0" ("c0", "c1", "c2", "c3", "c4", "c5", "c6", "c7") AS (SELECT "m0"."id" AS "c0", "m0"."customer" AS "c1", "m0"."amount" AS "c2", "m0"."nn" AS "c3", "m0"."flag" AS "c4", "m1"."id" AS "c5", "m1"."order_id" AS "c6", "m1"."qty" AS "c7" FROM "public"."s03 orders" AS "m0" LEFT JOIN "public"."s03 items" AS "m1" ON ("m1"."order_id" = "m0"."id")), "p1" ("c0", "c1", "c2", "c3") AS (SELECT "t0"."c0" AS "c0", "t0"."c1" AS "c1", "t0"."c2" AS "c2", COUNT("t0"."c5") AS "c3" FROM "p0" AS "t0" GROUP BY "t0"."c0", "t0"."c1", "t0"."c2"), "p2" ("c0", "c1", "c2", "c3") AS (SELECT "t1"."c0" AS "c0", "t1"."c1" AS "c1", "t1"."c2" AS "c2", "t1"."c3" AS "c3" FROM "p1" AS "t1"), "p3" ("c0", "c1", "c2") AS (SELECT "s2"."c1" AS "c0", CAST(SUM(CAST("s2"."c2" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c1", CAST(SUM(CAST("s2"."c3" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c2" FROM "p2" AS "s2" GROUP BY "s2"."c1") SELECT "t3"."c0" AS "customer", "t3"."c1" AS "revenue", "t3"."c2" AS "lines" FROM "p3" AS "t3"'
    ),
    ("T1", "mysql"): (
        "WITH `p0` (`c0`, `c1`, `c2`, `c3`, `c4`, `c5`, `c6`, `c7`) AS (SELECT `m0`.`id` AS `c0`, `m0`.`customer` AS `c1`, `m0`.`amount` AS `c2`, `m0`.`nn` AS `c3`, `m0`.`flag` AS `c4`, `m1`.`id` AS `c5`, `m1`.`order_id` AS `c6`, `m1`.`qty` AS `c7` FROM `phase66`.`s03 orders` AS `m0` LEFT JOIN `phase66`.`s03 items` AS `m1` ON (`m1`.`order_id` = `m0`.`id`)), `p1` (`c0`, `c1`, `c2`, `c3`) AS (SELECT `t0`.`c0` AS `c0`, `t0`.`c1` AS `c1`, `t0`.`c2` AS `c2`, COUNT(`t0`.`c5`) AS `c3` FROM `p0` AS `t0` GROUP BY `t0`.`c0`, `t0`.`c1`, `t0`.`c2`), `p2` (`c0`, `c1`, `c2`, `c3`) AS (SELECT `t1`.`c0` AS `c0`, `t1`.`c1` AS `c1`, `t1`.`c2` AS `c2`, `t1`.`c3` AS `c3` FROM `p1` AS `t1`), `p3` (`c0`, `c1`, `c2`) AS (SELECT `s2`.`c1` AS `c0`, CASE WHEN SUM(`s2`.`c2`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`s2`.`c2`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`s2`.`c2`) AS SIGNED) END AS `c1`, CASE WHEN SUM(`s2`.`c3`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`s2`.`c3`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`s2`.`c3`) AS SIGNED) END AS `c2` FROM `p2` AS `s2` GROUP BY `s2`.`c1`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t3`.`c0` AS `customer`, `t3`.`c1` AS `revenue`, `t3`.`c2` AS `lines` FROM `p3` AS `t3`"
    ),
    ("T2", "postgres"): (
        'WITH "p0" ("c0", "c1", "c2", "c3", "c4", "c5", "c6", "c7") AS (SELECT "m0"."id" AS "c0", "m0"."customer" AS "c1", "m0"."amount" AS "c2", "m0"."nn" AS "c3", "m0"."flag" AS "c4", "m1"."id" AS "c5", "m1"."order_id" AS "c6", "m1"."qty" AS "c7" FROM "public"."s03 orders" AS "m0" LEFT JOIN "public"."s03 items" AS "m1" ON ("m1"."order_id" = "m0"."id")), "p1" ("c0", "c1", "c2") AS (SELECT "t0"."c0" AS "c0", "t0"."c1" AS "c1", CAST(SUM(CAST("t0"."c7" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c2" FROM "p0" AS "t0" GROUP BY "t0"."c0", "t0"."c1"), "p2" ("c0", "c1", "c2") AS (SELECT "t1"."c0" AS "c0", "t1"."c1" AS "c1", "t1"."c2" AS "c2" FROM "p1" AS "t1"), "p3" ("c0", "c1") AS (SELECT "s2"."c1" AS "c0", CAST(SUM(CAST("s2"."c2" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c1" FROM "p2" AS "s2" GROUP BY "s2"."c1") SELECT "t3"."c0" AS "customer", "t3"."c1" AS "qty" FROM "p3" AS "t3"'
    ),
    ("T2", "mysql"): (
        "WITH `p0` (`c0`, `c1`, `c2`, `c3`, `c4`, `c5`, `c6`, `c7`) AS (SELECT `m0`.`id` AS `c0`, `m0`.`customer` AS `c1`, `m0`.`amount` AS `c2`, `m0`.`nn` AS `c3`, `m0`.`flag` AS `c4`, `m1`.`id` AS `c5`, `m1`.`order_id` AS `c6`, `m1`.`qty` AS `c7` FROM `phase66`.`s03 orders` AS `m0` LEFT JOIN `phase66`.`s03 items` AS `m1` ON (`m1`.`order_id` = `m0`.`id`)), `p1` (`c0`, `c1`, `c2`) AS (SELECT `t0`.`c0` AS `c0`, `t0`.`c1` AS `c1`, CASE WHEN SUM(`t0`.`c7`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`t0`.`c7`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`t0`.`c7`) AS SIGNED) END AS `c2` FROM `p0` AS `t0` GROUP BY `t0`.`c0`, `t0`.`c1`), `p2` (`c0`, `c1`, `c2`) AS (SELECT `t1`.`c0` AS `c0`, `t1`.`c1` AS `c1`, `t1`.`c2` AS `c2` FROM `p1` AS `t1`), `p3` (`c0`, `c1`) AS (SELECT `s2`.`c1` AS `c0`, CASE WHEN SUM(`s2`.`c2`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`s2`.`c2`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`s2`.`c2`) AS SIGNED) END AS `c1` FROM `p2` AS `s2` GROUP BY `s2`.`c1`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t3`.`c0` AS `customer`, `t3`.`c1` AS `qty` FROM `p3` AS `t3`"
    ),
    ("c3_zero", "postgres"): (
        'WITH "p0" ("c0") AS (SELECT COALESCE(CAST(SUM(CASE WHEN ("s0"."id" > CAST(0 AS pg_catalog.int8)) THEN CAST("s0"."amount" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c0" FROM "public"."s03 orders" AS "s0") SELECT "t1"."c0" AS "z" FROM "p0" AS "t1"'
    ),
    ("c3_zero", "mysql"): (
        "WITH `p0` (`c0`) AS (SELECT COALESCE(CASE WHEN SUM(CASE WHEN (`s0`.`id` > CAST(0 AS SIGNED)) THEN `s0`.`amount` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN (`s0`.`id` > CAST(0 AS SIGNED)) THEN `s0`.`amount` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN (`s0`.`id` > CAST(0 AS SIGNED)) THEN `s0`.`amount` END) AS SIGNED) END, 0) AS `c0` FROM `phase66`.`s03 orders` AS `s0`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t1`.`c0` AS `z` FROM `p0` AS `t1`"
    ),
    ("c3_largest", "postgres"): (
        'WITH "p0" ("c0") AS (SELECT COALESCE(CAST(SUM(CASE WHEN ("s0"."id" > CAST(9223372036854775807 AS pg_catalog.int8)) THEN CAST("s0"."amount" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c0" FROM "public"."s03 orders" AS "s0") SELECT "t1"."c0" AS "z" FROM "p0" AS "t1"'
    ),
    ("c3_largest", "mysql"): (
        "WITH `p0` (`c0`) AS (SELECT COALESCE(CASE WHEN SUM(CASE WHEN (`s0`.`id` > CAST(9223372036854775807 AS SIGNED)) THEN `s0`.`amount` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN (`s0`.`id` > CAST(9223372036854775807 AS SIGNED)) THEN `s0`.`amount` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN (`s0`.`id` > CAST(9223372036854775807 AS SIGNED)) THEN `s0`.`amount` END) AS SIGNED) END, 0) AS `c0` FROM `phase66`.`s03 orders` AS `s0`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t1`.`c0` AS `z` FROM `p0` AS `t1`"
    ),
}
# The MySQL blockers (code, detail, line, column) of each S03_REFUSALS shape,
# under either policy.
S03_REFUSAL_BLOCKERS = {
    "c1_beside_composed": [
        ("PIE-B1004", "sum_range_proof_missing", 20, 9),
        ("PIE-B1004", "sum_range_proof_missing", 21, 9),
    ],
    "ctl_c_other_operator": [
        ("PIE-B1004", "sum_range_proof_missing", 18, 9),
    ],
    "ctl_c_test_on_int_isnone": [
        ("PIE-B1004", "sum_range_proof_missing", 18, 9),
        ("PIE-B1004", "sum_range_proof_missing", 19, 9),
    ],
}


# MC G6 (JOIN extension): three sources, each with a declared unique key on
# its non-null `id`, and fields that most forms never read.
JOIN_HEADER = """shape Order:
    id: Int
    customer: Int
    amount: Int | None
    nn: Int
    region: Text
    prio: Int | None
    order_key = unique(id)
shape Item:
    id: Int
    order_id: Int
    qty: Int | None
    units: Int
    note: Text | None
    item_key = unique(id)
shape Customer:
    id: Int
    tier: Int | None
    city: Text
    customer_key = unique(id)
source orders: Order = {target}.table("orders")
source items: Item = {target}.table("items")
source customers: Customer = {target}.table("customers")
"""


# S03's JOIN neighbours that the G6 law opens (PREREG P1-P9, MC.14 and
# Phase74 lesson 4), left S03_REFUSALS for this table, each
# over s03_world with the extra fields it names.
G6_S03_CELLS = {
    "ctl_j_from_side_key": (
        "query result:\n    from items\n    let o = orders\n    inner join o on o.id == items.order_id\n    group by items.order_id\n    select:\n        order_id = items.order_id\n        qty = sum(items.qty)\n",
        None,
    ),
    "ctl_j_inner_joined_side": (
        "query result:\n    from orders\n    let i = items\n    inner join i on i.order_id == orders.id\n    group by orders.id\n    select:\n        id = orders.id\n        qty = sum(i.qty)\n",
        None,
    ),
    "ctl_j_two_sums": (
        "query result:\n    from orders\n    let i = items\n    left join i on i.order_id == orders.id\n    group by orders.id\n    select:\n        id = orders.id\n        qty = sum(i.qty)\n        ids = sum(i.id)\n",
        None,
    ),
    "ctl_j_where": (
        "query result:\n    from orders\n    let i = items\n    left join i on i.order_id == orders.id\n    where orders.nn > 0\n    group by orders.id\n    select:\n        id = orders.id\n        qty = sum(i.qty)\n",
        None,
    ),
    "j1_left": (S03_FORMS["J1"].replace("inner join", "left join"), None),
    "j2_on_reversed": (
        S03_FORMS["J2"].replace("i.order_id == orders.id", "orders.id == i.order_id"),
        None,
    ),
    "j2_parenthesized_on": (
        S03_FORMS["J2"].replace(
            "on i.order_id == orders.id", "on (i.order_id == orders.id)"
        ),
        None,
    ),
    "j2_parenthesized_sum": (
        S03_FORMS["J2"].replace("qty = sum(i.qty)", "qty = (sum(i.qty))"),
        None,
    ),
    "j2_wider_items": (S03_FORMS["J2"], {"items": ("note",)}),
}


# MC G7 (Conditional `sum` extension): the thirteen forms of the G7 list's
# preregistration over S03_HEADER's `orders` (s03_world), each in G2's cell
# with conditional sums: compound tests and negative literals (T), a
# conditional sum beside `count()`, a direct sum and other aggregates (B), and
# through a WHERE or a `let` (M); the SQL each emits (also the G7 campaign's
# byte source).
G7_FORMS = {
    "T1": "query result:\n    from orders\n    group by customer\n    select:\n        customer\n        paid = sum(o.amount for o in group if o.flag and o.id > 3)\n",
    "T2": "query result:\n    from orders\n    select:\n        x = sum(o.amount for o in group if o.flag or o.id > 5)\n        y = sum(o.nn for o in group if o.flag is None and not (o.id > 2))\n",
    "T3": "query result:\n    from orders\n    select:\n        z = sum(o.amount for o in group if o.id > -5)\n",
    "T4": "query result:\n    from orders\n    group by customer\n    select:\n        customer\n        t = sum(o.nn for o in group if not (o.flag or o.amount > -3))\n",
    "T5": "query result:\n    from orders\n    select:\n        x = sum(o.amount for o in group if (o.flag is None or o.customer > -2) and (not o.flag or o.nn > -9223372036854775807))\n",
    "T6": "query result:\n    from orders\n    group by customer\n    select:\n        k = customer\n        s = sum(o.customer for o in group if o.flag or o.flag is None)\n        t = sum(o.nn for o in group if not o.flag)\n",
    "B1": "query result:\n    from orders\n    group by customer\n    select:\n        customer\n        paid = sum(o.amount for o in group if o.flag)\n        c = count()\n",
    "B2": "query result:\n    from orders\n    group by customer\n    select:\n        customer\n        x = sum(amount)\n        y = sum(o.amount for o in group if o.flag)\n        c = count()\n",
    "B3": "query result:\n    from orders\n    select:\n        x = sum(nn)\n        y = sum(o.nn for o in group if o.id > 3)\n        r = count()\n        hi = max(amount)\n        lo = min(customer)\n",
    "B4": "query result:\n    from orders\n    group by customer, nn\n    select:\n        customer\n        nn\n        x = sum(o.amount for o in group if o.flag)\n        y = sum(o.customer for o in group if o.amount > 0)\n        m = count(amount)\n        d = count_distinct(amount)\n        mean = avg(amount)\n",
    "M1": "query result:\n    from orders\n    where nn > 0\n    group by customer\n    select:\n        customer\n        paid = sum(o.amount for o in group if o.flag)\n",
    "M2": "query result:\n    from orders\n    where id > -4\n    group by amount\n    select:\n        a = amount\n        x = sum(o.nn for o in group if o.flag and not (o.nn > 7))\n        y = sum(nn)\n",
    "M3": "query result:\n    from orders\n    let v = nn\n    where id > 3\n    select:\n        x = sum(v)\n        y = sum(o.amount for o in group if o.flag is None or o.id > 6)\n",
}
G7_FORM_SQL = {
    ("T1", "postgres"): (
        'WITH "p0" ("c0", "c1") AS (SELECT "s0"."customer" AS "c0", COALESCE(CAST(SUM(CASE WHEN ("s0"."flag" AND ("s0"."id" > CAST(3 AS pg_catalog.int8))) THEN CAST("s0"."amount" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c1" FROM "public"."s03 orders" AS "s0" GROUP BY "s0"."customer") SELECT "t1"."c0" AS "customer", "t1"."c1" AS "paid" FROM "p0" AS "t1"'
    ),
    ("T1", "mysql"): (
        "WITH `p0` (`c0`, `c1`) AS (SELECT `s0`.`customer` AS `c0`, COALESCE(CASE WHEN SUM(CASE WHEN (`s0`.`flag` AND (`s0`.`id` > CAST(3 AS SIGNED))) THEN `s0`.`amount` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN (`s0`.`flag` AND (`s0`.`id` > CAST(3 AS SIGNED))) THEN `s0`.`amount` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN (`s0`.`flag` AND (`s0`.`id` > CAST(3 AS SIGNED))) THEN `s0`.`amount` END) AS SIGNED) END, 0) AS `c1` FROM `phase66`.`s03 orders` AS `s0` GROUP BY `s0`.`customer`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t1`.`c0` AS `customer`, `t1`.`c1` AS `paid` FROM `p0` AS `t1`"
    ),
    ("T2", "postgres"): (
        'WITH "p0" ("c0", "c1") AS (SELECT COALESCE(CAST(SUM(CASE WHEN ("s0"."flag" OR ("s0"."id" > CAST(5 AS pg_catalog.int8))) THEN CAST("s0"."amount" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c0", COALESCE(CAST(SUM(CASE WHEN (("s0"."flag" IS NULL) AND (NOT ("s0"."id" > CAST(2 AS pg_catalog.int8)))) THEN CAST("s0"."nn" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c1" FROM "public"."s03 orders" AS "s0") SELECT "t1"."c0" AS "x", "t1"."c1" AS "y" FROM "p0" AS "t1"'
    ),
    ("T2", "mysql"): (
        "WITH `p0` (`c0`, `c1`) AS (SELECT COALESCE(CASE WHEN SUM(CASE WHEN (`s0`.`flag` OR (`s0`.`id` > CAST(5 AS SIGNED))) THEN `s0`.`amount` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN (`s0`.`flag` OR (`s0`.`id` > CAST(5 AS SIGNED))) THEN `s0`.`amount` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN (`s0`.`flag` OR (`s0`.`id` > CAST(5 AS SIGNED))) THEN `s0`.`amount` END) AS SIGNED) END, 0) AS `c0`, COALESCE(CASE WHEN SUM(CASE WHEN ((`s0`.`flag` IS NULL) AND (NOT (`s0`.`id` > CAST(2 AS SIGNED)))) THEN `s0`.`nn` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN ((`s0`.`flag` IS NULL) AND (NOT (`s0`.`id` > CAST(2 AS SIGNED)))) THEN `s0`.`nn` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN ((`s0`.`flag` IS NULL) AND (NOT (`s0`.`id` > CAST(2 AS SIGNED)))) THEN `s0`.`nn` END) AS SIGNED) END, 0) AS `c1` FROM `phase66`.`s03 orders` AS `s0`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t1`.`c0` AS `x`, `t1`.`c1` AS `y` FROM `p0` AS `t1`"
    ),
    ("T3", "postgres"): (
        'WITH "p0" ("c0") AS (SELECT COALESCE(CAST(SUM(CASE WHEN ("s0"."id" > (-CAST(5 AS pg_catalog.int8))) THEN CAST("s0"."amount" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c0" FROM "public"."s03 orders" AS "s0") SELECT "t1"."c0" AS "z" FROM "p0" AS "t1"'
    ),
    ("T3", "mysql"): (
        "WITH `p0` (`c0`) AS (SELECT COALESCE(CASE WHEN SUM(CASE WHEN (`s0`.`id` > (-CAST(5 AS SIGNED))) THEN `s0`.`amount` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN (`s0`.`id` > (-CAST(5 AS SIGNED))) THEN `s0`.`amount` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN (`s0`.`id` > (-CAST(5 AS SIGNED))) THEN `s0`.`amount` END) AS SIGNED) END, 0) AS `c0` FROM `phase66`.`s03 orders` AS `s0`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t1`.`c0` AS `z` FROM `p0` AS `t1`"
    ),
    ("T4", "postgres"): (
        'WITH "p0" ("c0", "c1") AS (SELECT "s0"."customer" AS "c0", COALESCE(CAST(SUM(CASE WHEN (NOT ("s0"."flag" OR ("s0"."amount" > (-CAST(3 AS pg_catalog.int8))))) THEN CAST("s0"."nn" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c1" FROM "public"."s03 orders" AS "s0" GROUP BY "s0"."customer") SELECT "t1"."c0" AS "customer", "t1"."c1" AS "t" FROM "p0" AS "t1"'
    ),
    ("T4", "mysql"): (
        "WITH `p0` (`c0`, `c1`) AS (SELECT `s0`.`customer` AS `c0`, COALESCE(CASE WHEN SUM(CASE WHEN (NOT (`s0`.`flag` OR (`s0`.`amount` > (-CAST(3 AS SIGNED))))) THEN `s0`.`nn` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN (NOT (`s0`.`flag` OR (`s0`.`amount` > (-CAST(3 AS SIGNED))))) THEN `s0`.`nn` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN (NOT (`s0`.`flag` OR (`s0`.`amount` > (-CAST(3 AS SIGNED))))) THEN `s0`.`nn` END) AS SIGNED) END, 0) AS `c1` FROM `phase66`.`s03 orders` AS `s0` GROUP BY `s0`.`customer`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t1`.`c0` AS `customer`, `t1`.`c1` AS `t` FROM `p0` AS `t1`"
    ),
    ("T5", "postgres"): (
        'WITH "p0" ("c0") AS (SELECT COALESCE(CAST(SUM(CASE WHEN ((("s0"."flag" IS NULL) OR ("s0"."customer" > (-CAST(2 AS pg_catalog.int8)))) AND ((NOT "s0"."flag") OR ("s0"."nn" > (-CAST(9223372036854775807 AS pg_catalog.int8))))) THEN CAST("s0"."amount" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c0" FROM "public"."s03 orders" AS "s0") SELECT "t1"."c0" AS "x" FROM "p0" AS "t1"'
    ),
    ("T5", "mysql"): (
        "WITH `p0` (`c0`) AS (SELECT COALESCE(CASE WHEN SUM(CASE WHEN (((`s0`.`flag` IS NULL) OR (`s0`.`customer` > (-CAST(2 AS SIGNED)))) AND ((NOT `s0`.`flag`) OR (`s0`.`nn` > (-CAST(9223372036854775807 AS SIGNED))))) THEN `s0`.`amount` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN (((`s0`.`flag` IS NULL) OR (`s0`.`customer` > (-CAST(2 AS SIGNED)))) AND ((NOT `s0`.`flag`) OR (`s0`.`nn` > (-CAST(9223372036854775807 AS SIGNED))))) THEN `s0`.`amount` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN (((`s0`.`flag` IS NULL) OR (`s0`.`customer` > (-CAST(2 AS SIGNED)))) AND ((NOT `s0`.`flag`) OR (`s0`.`nn` > (-CAST(9223372036854775807 AS SIGNED))))) THEN `s0`.`amount` END) AS SIGNED) END, 0) AS `c0` FROM `phase66`.`s03 orders` AS `s0`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t1`.`c0` AS `x` FROM `p0` AS `t1`"
    ),
    ("T6", "postgres"): (
        'WITH "p0" ("c0", "c1", "c2") AS (SELECT "s0"."customer" AS "c0", COALESCE(CAST(SUM(CASE WHEN ("s0"."flag" OR ("s0"."flag" IS NULL)) THEN CAST("s0"."customer" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c1", COALESCE(CAST(SUM(CASE WHEN (NOT "s0"."flag") THEN CAST("s0"."nn" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c2" FROM "public"."s03 orders" AS "s0" GROUP BY "s0"."customer") SELECT "t1"."c0" AS "k", "t1"."c1" AS "s", "t1"."c2" AS "t" FROM "p0" AS "t1"'
    ),
    ("T6", "mysql"): (
        "WITH `p0` (`c0`, `c1`, `c2`) AS (SELECT `s0`.`customer` AS `c0`, COALESCE(CASE WHEN SUM(CASE WHEN (`s0`.`flag` OR (`s0`.`flag` IS NULL)) THEN `s0`.`customer` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN (`s0`.`flag` OR (`s0`.`flag` IS NULL)) THEN `s0`.`customer` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN (`s0`.`flag` OR (`s0`.`flag` IS NULL)) THEN `s0`.`customer` END) AS SIGNED) END, 0) AS `c1`, COALESCE(CASE WHEN SUM(CASE WHEN (NOT `s0`.`flag`) THEN `s0`.`nn` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN (NOT `s0`.`flag`) THEN `s0`.`nn` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN (NOT `s0`.`flag`) THEN `s0`.`nn` END) AS SIGNED) END, 0) AS `c2` FROM `phase66`.`s03 orders` AS `s0` GROUP BY `s0`.`customer`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t1`.`c0` AS `k`, `t1`.`c1` AS `s`, `t1`.`c2` AS `t` FROM `p0` AS `t1`"
    ),
    ("B1", "postgres"): (
        'WITH "p0" ("c0", "c1", "c2") AS (SELECT "s0"."customer" AS "c0", COALESCE(CAST(SUM(CASE WHEN "s0"."flag" THEN CAST("s0"."amount" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c1", COUNT(*) AS "c2" FROM "public"."s03 orders" AS "s0" GROUP BY "s0"."customer") SELECT "t1"."c0" AS "customer", "t1"."c1" AS "paid", "t1"."c2" AS "c" FROM "p0" AS "t1"'
    ),
    ("B1", "mysql"): (
        "WITH `p0` (`c0`, `c1`, `c2`) AS (SELECT `s0`.`customer` AS `c0`, COALESCE(CASE WHEN SUM(CASE WHEN `s0`.`flag` THEN `s0`.`amount` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN `s0`.`flag` THEN `s0`.`amount` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN `s0`.`flag` THEN `s0`.`amount` END) AS SIGNED) END, 0) AS `c1`, COUNT(*) AS `c2` FROM `phase66`.`s03 orders` AS `s0` GROUP BY `s0`.`customer`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t1`.`c0` AS `customer`, `t1`.`c1` AS `paid`, `t1`.`c2` AS `c` FROM `p0` AS `t1`"
    ),
    ("B2", "postgres"): (
        'WITH "p0" ("c0", "c1", "c2", "c3") AS (SELECT "s0"."customer" AS "c0", CAST(SUM(CAST("s0"."amount" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c1", COALESCE(CAST(SUM(CASE WHEN "s0"."flag" THEN CAST("s0"."amount" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c2", COUNT(*) AS "c3" FROM "public"."s03 orders" AS "s0" GROUP BY "s0"."customer") SELECT "t1"."c0" AS "customer", "t1"."c1" AS "x", "t1"."c2" AS "y", "t1"."c3" AS "c" FROM "p0" AS "t1"'
    ),
    ("B2", "mysql"): (
        "WITH `p0` (`c0`, `c1`, `c2`, `c3`) AS (SELECT `s0`.`customer` AS `c0`, CASE WHEN SUM(`s0`.`amount`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`s0`.`amount`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`s0`.`amount`) AS SIGNED) END AS `c1`, COALESCE(CASE WHEN SUM(CASE WHEN `s0`.`flag` THEN `s0`.`amount` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN `s0`.`flag` THEN `s0`.`amount` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN `s0`.`flag` THEN `s0`.`amount` END) AS SIGNED) END, 0) AS `c2`, COUNT(*) AS `c3` FROM `phase66`.`s03 orders` AS `s0` GROUP BY `s0`.`customer`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t1`.`c0` AS `customer`, `t1`.`c1` AS `x`, `t1`.`c2` AS `y`, `t1`.`c3` AS `c` FROM `p0` AS `t1`"
    ),
    ("B3", "postgres"): (
        'WITH "p0" ("c0", "c1", "c2", "c3", "c4") AS (SELECT CAST(SUM(CAST("s0"."nn" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c0", COALESCE(CAST(SUM(CASE WHEN ("s0"."id" > CAST(3 AS pg_catalog.int8)) THEN CAST("s0"."nn" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c1", COUNT(*) AS "c2", MAX("s0"."amount") AS "c3", MIN("s0"."customer") AS "c4" FROM "public"."s03 orders" AS "s0") SELECT "t1"."c0" AS "x", "t1"."c1" AS "y", "t1"."c2" AS "r", "t1"."c3" AS "hi", "t1"."c4" AS "lo" FROM "p0" AS "t1"'
    ),
    ("B3", "mysql"): (
        "WITH `p0` (`c0`, `c1`, `c2`, `c3`, `c4`) AS (SELECT CASE WHEN SUM(`s0`.`nn`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`s0`.`nn`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`s0`.`nn`) AS SIGNED) END AS `c0`, COALESCE(CASE WHEN SUM(CASE WHEN (`s0`.`id` > CAST(3 AS SIGNED)) THEN `s0`.`nn` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN (`s0`.`id` > CAST(3 AS SIGNED)) THEN `s0`.`nn` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN (`s0`.`id` > CAST(3 AS SIGNED)) THEN `s0`.`nn` END) AS SIGNED) END, 0) AS `c1`, COUNT(*) AS `c2`, MAX(`s0`.`amount`) AS `c3`, CAST(MIN(`s0`.`customer`) AS SIGNED) AS `c4` FROM `phase66`.`s03 orders` AS `s0`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t1`.`c0` AS `x`, `t1`.`c1` AS `y`, `t1`.`c2` AS `r`, `t1`.`c3` AS `hi`, `t1`.`c4` AS `lo` FROM `p0` AS `t1`"
    ),
    ("B4", "postgres"): (
        'WITH "p0" ("c0", "c1", "c2", "c3", "c4", "c5", "c6") AS (SELECT "s0"."customer" AS "c0", "s0"."nn" AS "c1", COALESCE(CAST(SUM(CASE WHEN "s0"."flag" THEN CAST("s0"."amount" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c2", COALESCE(CAST(SUM(CASE WHEN ("s0"."amount" > CAST(0 AS pg_catalog.int8)) THEN CAST("s0"."customer" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c3", COUNT("s0"."amount") AS "c4", COUNT(DISTINCT "s0"."amount") AS "c5", AVG(CAST("s0"."amount" AS pg_catalog.float8)) AS "c6" FROM "public"."s03 orders" AS "s0" GROUP BY "s0"."customer", "s0"."nn") SELECT "t1"."c0" AS "customer", "t1"."c1" AS "nn", "t1"."c2" AS "x", "t1"."c3" AS "y", "t1"."c4" AS "m", "t1"."c5" AS "d", "t1"."c6" AS "mean" FROM "p0" AS "t1"'
    ),
    ("B4", "mysql"): (
        "WITH `p0` (`c0`, `c1`, `c2`, `c3`, `c4`, `c5`, `c6`) AS (SELECT `s0`.`customer` AS `c0`, `s0`.`nn` AS `c1`, COALESCE(CASE WHEN SUM(CASE WHEN `s0`.`flag` THEN `s0`.`amount` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN `s0`.`flag` THEN `s0`.`amount` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN `s0`.`flag` THEN `s0`.`amount` END) AS SIGNED) END, 0) AS `c2`, COALESCE(CASE WHEN SUM(CASE WHEN (`s0`.`amount` > CAST(0 AS SIGNED)) THEN `s0`.`customer` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN (`s0`.`amount` > CAST(0 AS SIGNED)) THEN `s0`.`customer` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN (`s0`.`amount` > CAST(0 AS SIGNED)) THEN `s0`.`customer` END) AS SIGNED) END, 0) AS `c3`, COUNT(`s0`.`amount`) AS `c4`, COUNT(DISTINCT `s0`.`amount`) AS `c5`, AVG(CAST(`s0`.`amount` AS DOUBLE)) AS `c6` FROM `phase66`.`s03 orders` AS `s0` GROUP BY `s0`.`customer`, `s0`.`nn`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t1`.`c0` AS `customer`, `t1`.`c1` AS `nn`, `t1`.`c2` AS `x`, `t1`.`c3` AS `y`, `t1`.`c4` AS `m`, `t1`.`c5` AS `d`, `t1`.`c6` AS `mean` FROM `p0` AS `t1`"
    ),
    ("M1", "postgres"): (
        'WITH "p0" ("c0", "c1", "c2", "c3", "c4") AS (SELECT "s0"."id" AS "c0", "s0"."customer" AS "c1", "s0"."amount" AS "c2", "s0"."nn" AS "c3", "s0"."flag" AS "c4" FROM "public"."s03 orders" AS "s0" WHERE ("s0"."nn" > CAST(0 AS pg_catalog.int8))), "p1" ("c0", "c1") AS (SELECT "t1"."c1" AS "c0", COALESCE(CAST(SUM(CASE WHEN "t1"."c4" THEN CAST("t1"."c2" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c1" FROM "p0" AS "t1" GROUP BY "t1"."c1") SELECT "t2"."c0" AS "customer", "t2"."c1" AS "paid" FROM "p1" AS "t2"'
    ),
    ("M1", "mysql"): (
        "WITH `p0` (`c0`, `c1`, `c2`, `c3`, `c4`) AS (SELECT `s0`.`id` AS `c0`, `s0`.`customer` AS `c1`, `s0`.`amount` AS `c2`, `s0`.`nn` AS `c3`, `s0`.`flag` AS `c4` FROM `phase66`.`s03 orders` AS `s0` WHERE (`s0`.`nn` > CAST(0 AS SIGNED))), `p1` (`c0`, `c1`) AS (SELECT `t1`.`c1` AS `c0`, COALESCE(CASE WHEN SUM(CASE WHEN `t1`.`c4` THEN `t1`.`c2` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN `t1`.`c4` THEN `t1`.`c2` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN `t1`.`c4` THEN `t1`.`c2` END) AS SIGNED) END, 0) AS `c1` FROM `p0` AS `t1` GROUP BY `t1`.`c1`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t2`.`c0` AS `customer`, `t2`.`c1` AS `paid` FROM `p1` AS `t2`"
    ),
    ("M2", "postgres"): (
        'WITH "p0" ("c0", "c1", "c2", "c3", "c4") AS (SELECT "s0"."id" AS "c0", "s0"."customer" AS "c1", "s0"."amount" AS "c2", "s0"."nn" AS "c3", "s0"."flag" AS "c4" FROM "public"."s03 orders" AS "s0" WHERE ("s0"."id" > (-CAST(4 AS pg_catalog.int8)))), "p1" ("c0", "c1", "c2") AS (SELECT "t1"."c2" AS "c0", COALESCE(CAST(SUM(CASE WHEN ("t1"."c4" AND (NOT ("t1"."c3" > CAST(7 AS pg_catalog.int8)))) THEN CAST("t1"."c3" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c1", CAST(SUM(CAST("t1"."c3" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c2" FROM "p0" AS "t1" GROUP BY "t1"."c2") SELECT "t2"."c0" AS "a", "t2"."c1" AS "x", "t2"."c2" AS "y" FROM "p1" AS "t2"'
    ),
    ("M2", "mysql"): (
        "WITH `p0` (`c0`, `c1`, `c2`, `c3`, `c4`) AS (SELECT `s0`.`id` AS `c0`, `s0`.`customer` AS `c1`, `s0`.`amount` AS `c2`, `s0`.`nn` AS `c3`, `s0`.`flag` AS `c4` FROM `phase66`.`s03 orders` AS `s0` WHERE (`s0`.`id` > (-CAST(4 AS SIGNED)))), `p1` (`c0`, `c1`, `c2`) AS (SELECT `t1`.`c2` AS `c0`, COALESCE(CASE WHEN SUM(CASE WHEN (`t1`.`c4` AND (NOT (`t1`.`c3` > CAST(7 AS SIGNED)))) THEN `t1`.`c3` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN (`t1`.`c4` AND (NOT (`t1`.`c3` > CAST(7 AS SIGNED)))) THEN `t1`.`c3` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN (`t1`.`c4` AND (NOT (`t1`.`c3` > CAST(7 AS SIGNED)))) THEN `t1`.`c3` END) AS SIGNED) END, 0) AS `c1`, CASE WHEN SUM(`t1`.`c3`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`t1`.`c3`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`t1`.`c3`) AS SIGNED) END AS `c2` FROM `p0` AS `t1` GROUP BY `t1`.`c2`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t2`.`c0` AS `a`, `t2`.`c1` AS `x`, `t2`.`c2` AS `y` FROM `p1` AS `t2`"
    ),
    ("M3", "postgres"): (
        'WITH "p0" ("c0", "c1", "c2", "c3", "c4", "c5") AS (SELECT "s0"."id" AS "c0", "s0"."customer" AS "c1", "s0"."amount" AS "c2", "s0"."nn" AS "c3", "s0"."flag" AS "c4", "s0"."nn" AS "c5" FROM "public"."s03 orders" AS "s0"), "p1" ("c0", "c1", "c2", "c3", "c4", "c5") AS (SELECT "t1"."c0" AS "c0", "t1"."c1" AS "c1", "t1"."c2" AS "c2", "t1"."c3" AS "c3", "t1"."c4" AS "c4", "t1"."c5" AS "c5" FROM "p0" AS "t1" WHERE ("t1"."c0" > CAST(3 AS pg_catalog.int8))), "p2" ("c0", "c1") AS (SELECT CAST(SUM(CAST("t2"."c5" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c0", COALESCE(CAST(SUM(CASE WHEN (("t2"."c4" IS NULL) OR ("t2"."c0" > CAST(6 AS pg_catalog.int8))) THEN CAST("t2"."c2" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c1" FROM "p1" AS "t2") SELECT "t3"."c0" AS "x", "t3"."c1" AS "y" FROM "p2" AS "t3"'
    ),
    ("M3", "mysql"): (
        "WITH `p0` (`c0`, `c1`, `c2`, `c3`, `c4`, `c5`) AS (SELECT `s0`.`id` AS `c0`, `s0`.`customer` AS `c1`, `s0`.`amount` AS `c2`, `s0`.`nn` AS `c3`, `s0`.`flag` AS `c4`, `s0`.`nn` AS `c5` FROM `phase66`.`s03 orders` AS `s0`), `p1` (`c0`, `c1`, `c2`, `c3`, `c4`, `c5`) AS (SELECT `t1`.`c0` AS `c0`, `t1`.`c1` AS `c1`, `t1`.`c2` AS `c2`, `t1`.`c3` AS `c3`, `t1`.`c4` AS `c4`, `t1`.`c5` AS `c5` FROM `p0` AS `t1` WHERE (`t1`.`c0` > CAST(3 AS SIGNED))), `p2` (`c0`, `c1`) AS (SELECT CASE WHEN SUM(`t2`.`c5`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`t2`.`c5`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`t2`.`c5`) AS SIGNED) END AS `c0`, COALESCE(CASE WHEN SUM(CASE WHEN ((`t2`.`c4` IS NULL) OR (`t2`.`c0` > CAST(6 AS SIGNED))) THEN `t2`.`c2` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN ((`t2`.`c4` IS NULL) OR (`t2`.`c0` > CAST(6 AS SIGNED))) THEN `t2`.`c2` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN ((`t2`.`c4` IS NULL) OR (`t2`.`c0` > CAST(6 AS SIGNED))) THEN `t2`.`c2` END) AS SIGNED) END, 0) AS `c1` FROM `p1` AS `t2`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t3`.`c0` AS `x`, `t3`.`c1` AS `y` FROM `p2` AS `t3`"
    ),
}
_G7_BIG = "def big(x: Int) -> Bool: return x > 3\n"
_G7_IDB = "def idb(x: Bool | None) -> Bool | None: return x\n"
_G7_GT = "def gt(x: Int, n: Int) -> Bool: return x > n\n"
_G7_IDF = "def idf(x: Int | None) -> Int | None: return x\n"
_G7_THREE = "def three() -> Int: return 3\n"
_G7_SCALAR = "query result:\n    from orders\n    select:\n        z = sum(o.amount for o in group if %s)\n"


def _g7_t1(test):
    """T1 with another test."""
    return G7_FORMS["T1"].replace("o.flag and o.id > 3", test)


_G7_BOTH = ("preserve_literals", "bind_safe_literals")
# The neighbours the law opens (the list's P2-P15, MC.14; P1 is C1's own S03
# case), five of S03's eleven refusals it opens among them under their S03
# names (Phase74 lesson 4; T1, T3, B1, B2 and M1 are five more, and C3 under
# bind_safe_literals is its own S03 case), and S02's sum_filtered,
# each with the S03 form (S03_FORM_SQL) or the body whose SQL it emits on
# both targets, under preserve_literals (None: its own, BM's), and the
# policies it is in the cell under: a `def` at each position of a test counts
# by what it inlines to, and a bare GROUP BY key read in a test as the same
# read through the generator's variable.
G7_CELLS = {
    "c1_qualified_key": (
        S03_FORMS["C1"].replace("group by customer", "group by orders.customer"),
        "C1",
        _G7_BOTH,
    ),
    "c1_parenthesized_argument": (
        S03_FORMS["C1"].replace("sum(o.amount for", "sum((o.amount) for"),
        "C1",
        _G7_BOTH,
    ),
    "c2_parenthesized_test": (
        S03_FORMS["C2"].replace("if not o.flag", "if not (o.flag)"),
        "C2",
        _G7_BOTH,
    ),
    "c2_two_fields": (
        "query result:\n    from orders\n    select:\n        x = sum(o.amount for o in group if not o.flag)\n        y = sum(o.nn for o in group if o.flag is None)\n",
        None,
        _G7_BOTH,
    ),
    "ctl_c_narrow_argument": (
        S03_FORMS["C1"].replace("sum(o.amount for", "sum(o.customer for"),
        None,
        _G7_BOTH,
    ),
    "P8": (
        S03_FORMS["C1"].replace(
            "        customer\n        paid",
            "        customer = orders.customer\n        paid",
        ),
        "C1",
        _G7_BOTH,
    ),
    "P9": (
        S03_FORMS["C1"].replace(
            "paid = sum(o.amount for o in group if o.flag)",
            "paid = (sum(o.amount for o in group if o.flag))",
        ),
        "C1",
        _G7_BOTH,
    ),
    "P10_idb": (
        _G7_IDB + S03_FORMS["C1"].replace("if o.flag", "if idb(o.flag)"),
        "C1",
        _G7_BOTH,
    ),
    "P10_parentheses": (
        S03_FORMS["C1"].replace("if o.flag", "if ((o.flag))"),
        "C1",
        _G7_BOTH,
    ),
    "P11_nul": (
        "def nul(x: Bool | None) -> Bool: return x is None\n"
        + S03_FORMS["C2"].replace("if o.flag is None", "if nul(o.flag)"),
        "C2",
        _G7_BOTH,
    ),
    "P11_neg": (
        "def neg(x: Bool | None) -> Bool | None: return not x\n"
        + S03_FORMS["C2"].replace("if not o.flag", "if neg(o.flag)"),
        "C2",
        _G7_BOTH,
    ),
    "P11_not_idb": (
        _G7_IDB + S03_FORMS["C2"].replace("if not o.flag", "if not idb(o.flag)"),
        "C2",
        _G7_BOTH,
    ),
    **{
        "P12_" + name: (
            head + S03_FORMS["C3"].replace("o.id > 3", test),
            "C3",
            _G7_BOTH,
        )
        for name, head, test in (
            ("parenthesized_read", "", "(o.id) > 3"),
            ("parenthesized_literal", "", "o.id > (3)"),
            ("big", _G7_BIG, "big(o.id)"),
            ("gt", _G7_GT, "gt(o.id, 3)"),
            ("idf", _G7_IDF, "idf(o.id) > 3"),
            ("idn", "def idn(x: Int) -> Int: return x\n", "o.id > idn(3)"),
            ("big_idf", _G7_BIG + _G7_IDF, "big(idf(o.id))"),
            (
                "big2",
                _G7_BIG + "def big2(x: Int) -> Bool: return big(x)\n",
                "big2(o.id)",
            ),
            ("parenthesized_call", _G7_BIG, "(big(o.id))"),
            ("parenthesized_argument", _G7_BIG, "big((o.id))"),
        )
    },
    "P13_key": (
        _g7_t1("o.flag and customer > 2"),
        _g7_t1("o.flag and o.customer > 2"),
        _G7_BOTH,
    ),
    "P13_parenthesized_key": (
        _g7_t1("o.flag and (customer) > 2"),
        _g7_t1("o.flag and o.customer > 2"),
        _G7_BOTH,
    ),
    "P13_idf_key": (
        _G7_IDF + _g7_t1("o.flag and idf(customer) > 2"),
        _g7_t1("o.flag and o.customer > 2"),
        _G7_BOTH,
    ),
    "P13_big_key": (
        _G7_BIG + _g7_t1("o.flag and big(customer)"),
        _g7_t1("o.flag and o.customer > 3"),
        _G7_BOTH,
    ),
    "P13_m2": (
        G7_FORMS["M2"].replace("not (o.nn > 7)", "not (amount > 7)"),
        G7_FORMS["M2"].replace("not (o.nn > 7)", "not (o.amount > 7)"),
        ("preserve_literals",),
    ),
    "P13_b4": (
        G7_FORMS["B4"].replace("if o.amount > 0", "if nn > 0"),
        G7_FORMS["B4"].replace("if o.amount > 0", "if o.nn > 0"),
        _G7_BOTH,
    ),
    **{
        "P14_" + name: (_G7_SCALAR % test, None, _G7_BOTH)
        for name, test in (
            ("not_and", "not (o.flag and o.id > 3)"),
            ("not_none", "not (o.flag is None)"),
            ("not_not", "not not o.flag"),
            ("not_parenthesized_not", "not (not o.flag)"),
        )
    },
    "P15_three": (
        _G7_THREE + S03_FORMS["C3"].replace("o.id > 3", "o.id > three()"),
        "C3",
        _G7_BOTH,
    ),
    "P15_parenthesized_three": (
        _G7_THREE + S03_FORMS["C3"].replace("o.id > 3", "o.id > (three())"),
        "C3",
        _G7_BOTH,
    ),
    "P15_gt_three": (
        _G7_GT + _G7_THREE + S03_FORMS["C3"].replace("o.id > 3", "gt(o.id, three())"),
        "C3",
        _G7_BOTH,
    ),
    "P15_m3": (
        "def m3() -> Int: return -3\n"
        + S03_FORMS["C3"].replace("o.id > 3", "o.id > m3()"),
        S03_FORMS["C3"].replace("o.id > 3", "o.id > -3"),
        _G7_BOTH,
    ),
    "sum_filtered": (
        "query result:\n    from rows\n    group by k\n    select:\n        k\n        x = sum(o.a for o in group if o.id > 0)\n",
        None,
        _G7_BOTH,
    ),
    # G2's neighbour conditional_sum (a G2 refusal before G7).
    "g2_conditional_sum": (
        _G2_GROUPED + "        v = sum(o.c for o in group if o.n > 0)\n",
        None,
        _G7_BOTH,
    ),
}


# MC s03n: S03's neighbours that MC G7 and G8 hand on, which the s03n list's
# Law C (a conditional sum with one of ORDER BY, a relation alias, an
# imported source, a plain upstream and a HAVING line, each over the bases it
# names) and Law T (a chain over S03's T1 or T2 per-order bottom with one of
# T-1 to T-6) open. Its twelve run forms over s03_world: eight of S03's
# neighbours and four that the list adds beside them (G7's R3 and R7, C1
# with HAVING and G8's P3); ctl_t_second_where is T-1, T1 with `where lines
# > 0` in its second level, which reads the bottom's count column, and
# t1_wider_orders is T1 over an `orders` with one more nullable BIGINT field
# `note`, which no level reads (S03N_EXTRA).
S03N_FORMS = {
    "ctl_c_order_by": S03_FORMS["C1"] + "    order by customer\n",
    "r3_order_by": G7_FORMS["T1"] + "    order by:\n        customer\n",
    "ctl_c_upstream": "query up:\n    from orders\n    select:\n        customer\n        amount\n        flag\nquery result:\n    from up\n    group by customer\n    select:\n        customer\n        paid = sum(o.amount for o in group if o.flag)\n",
    "r7_upstream": "query up:\n    from orders\n    select:\n        customer\n        amount\n        flag\nquery result:\n    from up\n    group by customer\n    select:\n        customer\n        paid = sum(o.amount for o in group if not o.flag)\n",
    "c1_having": S03_FORMS["C1"] + "    having:\n        paid >= 0\n",
    "ctl_t_second_where": S03_FORMS["T1"].replace(
        "    from per_order\n", "    from per_order\n    where lines > 0\n"
    ),
    "t1_upstream_subset": S03_FORMS["T1"].replace("        id = orders.id\n", ""),
    "t1_wider_orders": S03_FORMS["T1"],
    "t2_upstream_subset": S03_FORMS["T2"].replace("        id = orders.id\n", ""),
    "t2_extra_upstream_count": S03_FORMS["T2"].replace(
        "        qty = sum(i.qty)\nquery result",
        "        qty = sum(i.qty)\n        n = count()\nquery result",
    ),
    "ctl_t_third_level": S03_FORMS["T2"].replace("query result:", "query mid:")
    + "query result:\n    from mid\n    select:\n        all_qty = sum(qty)\n",
    "t1_third_level": S03_FORMS["T1"].replace("query result:", "query per_customer:")
    + "query result:\n    from per_customer\n    select:\n        x = sum(revenue)\n        y = sum(lines)\n",
}
S03N_EXTRA = {"t1_wider_orders": {"orders": ("note",)}}


def s03n_world(directory, target, body, policy="preserve_literals"):
    """``body``, the body of one S03N_FORMS form, over s03_world with that
    form's extra fields (S03N_EXTRA); ValueError for any other body."""
    forms = [form for form, written in S03N_FORMS.items() if written == body]
    if len(forms) != 1:
        raise ValueError("not the body of an s03n form")
    return s03_world(directory, target, body, policy, extra=S03N_EXTRA.get(forms[0]))


# The SQL of each form on each target: PostgreSQL's main's own, MySQL's the
# s03n list's predictions, main's MySQL SQL of the form with each sum
# written `max` and each such MAX the guarded SUM, a conditional one inside
# S03's COALESCE (the list's BC and BT).
S03N_FORM_SQL = {
    ("ctl_c_order_by", "postgres"): (
        'WITH "p0" ("c0", "c1") AS (SELECT "s0"."customer" AS "c0", COALESCE(CAST(SUM(CASE WHEN "s0"."flag" THEN CAST("s0"."amount" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c1" FROM "public"."s03 orders" AS "s0" GROUP BY "s0"."customer"), "p1" ("c0", "c1", "c2") AS (SELECT "t1"."c0" AS "c0", "t1"."c1" AS "c1", "t1"."c0" AS "c2" FROM "p0" AS "t1") SELECT "t0"."c0" AS "customer", "t0"."c1" AS "paid" FROM "p1" AS "t0" ORDER BY "t0"."c2" ASC'
    ),
    ("ctl_c_order_by", "mysql"): (
        "WITH `p0` (`c0`, `c1`) AS (SELECT `s0`.`customer` AS `c0`, COALESCE(CASE WHEN SUM(CASE WHEN `s0`.`flag` THEN `s0`.`amount` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN `s0`.`flag` THEN `s0`.`amount` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN `s0`.`flag` THEN `s0`.`amount` END) AS SIGNED) END, 0) AS `c1` FROM `phase66`.`s03 orders` AS `s0` GROUP BY `s0`.`customer`), `p1` (`c0`, `c1`, `c2`) AS (SELECT `t1`.`c0` AS `c0`, `t1`.`c1` AS `c1`, `t1`.`c0` AS `c2` FROM `p0` AS `t1`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t0`.`c0` AS `customer`, `t0`.`c1` AS `paid` FROM `p1` AS `t0` ORDER BY `t0`.`c2` ASC"
    ),
    ("r3_order_by", "postgres"): (
        'WITH "p0" ("c0", "c1") AS (SELECT "s0"."customer" AS "c0", COALESCE(CAST(SUM(CASE WHEN ("s0"."flag" AND ("s0"."id" > CAST(3 AS pg_catalog.int8))) THEN CAST("s0"."amount" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c1" FROM "public"."s03 orders" AS "s0" GROUP BY "s0"."customer"), "p1" ("c0", "c1", "c2") AS (SELECT "t1"."c0" AS "c0", "t1"."c1" AS "c1", "t1"."c0" AS "c2" FROM "p0" AS "t1") SELECT "t0"."c0" AS "customer", "t0"."c1" AS "paid" FROM "p1" AS "t0" ORDER BY "t0"."c2" ASC'
    ),
    ("r3_order_by", "mysql"): (
        "WITH `p0` (`c0`, `c1`) AS (SELECT `s0`.`customer` AS `c0`, COALESCE(CASE WHEN SUM(CASE WHEN (`s0`.`flag` AND (`s0`.`id` > CAST(3 AS SIGNED))) THEN `s0`.`amount` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN (`s0`.`flag` AND (`s0`.`id` > CAST(3 AS SIGNED))) THEN `s0`.`amount` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN (`s0`.`flag` AND (`s0`.`id` > CAST(3 AS SIGNED))) THEN `s0`.`amount` END) AS SIGNED) END, 0) AS `c1` FROM `phase66`.`s03 orders` AS `s0` GROUP BY `s0`.`customer`), `p1` (`c0`, `c1`, `c2`) AS (SELECT `t1`.`c0` AS `c0`, `t1`.`c1` AS `c1`, `t1`.`c0` AS `c2` FROM `p0` AS `t1`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t0`.`c0` AS `customer`, `t0`.`c1` AS `paid` FROM `p1` AS `t0` ORDER BY `t0`.`c2` ASC"
    ),
    ("ctl_c_upstream", "postgres"): (
        'WITH "p0" ("c0", "c1", "c2") AS (SELECT "s0"."customer" AS "c0", "s0"."amount" AS "c1", "s0"."flag" AS "c2" FROM "public"."s03 orders" AS "s0"), "p1" ("c0", "c1") AS (SELECT "s1"."c0" AS "c0", COALESCE(CAST(SUM(CASE WHEN "s1"."c2" THEN CAST("s1"."c1" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c1" FROM "p0" AS "s1" GROUP BY "s1"."c0") SELECT "t2"."c0" AS "customer", "t2"."c1" AS "paid" FROM "p1" AS "t2"'
    ),
    ("ctl_c_upstream", "mysql"): (
        "WITH `p0` (`c0`, `c1`, `c2`) AS (SELECT `s0`.`customer` AS `c0`, `s0`.`amount` AS `c1`, `s0`.`flag` AS `c2` FROM `phase66`.`s03 orders` AS `s0`), `p1` (`c0`, `c1`) AS (SELECT `s1`.`c0` AS `c0`, COALESCE(CASE WHEN SUM(CASE WHEN `s1`.`c2` THEN `s1`.`c1` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN `s1`.`c2` THEN `s1`.`c1` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN `s1`.`c2` THEN `s1`.`c1` END) AS SIGNED) END, 0) AS `c1` FROM `p0` AS `s1` GROUP BY `s1`.`c0`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t2`.`c0` AS `customer`, `t2`.`c1` AS `paid` FROM `p1` AS `t2`"
    ),
    ("r7_upstream", "postgres"): (
        'WITH "p0" ("c0", "c1", "c2") AS (SELECT "s0"."customer" AS "c0", "s0"."amount" AS "c1", "s0"."flag" AS "c2" FROM "public"."s03 orders" AS "s0"), "p1" ("c0", "c1") AS (SELECT "s1"."c0" AS "c0", COALESCE(CAST(SUM(CASE WHEN (NOT "s1"."c2") THEN CAST("s1"."c1" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c1" FROM "p0" AS "s1" GROUP BY "s1"."c0") SELECT "t2"."c0" AS "customer", "t2"."c1" AS "paid" FROM "p1" AS "t2"'
    ),
    ("r7_upstream", "mysql"): (
        "WITH `p0` (`c0`, `c1`, `c2`) AS (SELECT `s0`.`customer` AS `c0`, `s0`.`amount` AS `c1`, `s0`.`flag` AS `c2` FROM `phase66`.`s03 orders` AS `s0`), `p1` (`c0`, `c1`) AS (SELECT `s1`.`c0` AS `c0`, COALESCE(CASE WHEN SUM(CASE WHEN (NOT `s1`.`c2`) THEN `s1`.`c1` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN (NOT `s1`.`c2`) THEN `s1`.`c1` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN (NOT `s1`.`c2`) THEN `s1`.`c1` END) AS SIGNED) END, 0) AS `c1` FROM `p0` AS `s1` GROUP BY `s1`.`c0`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t2`.`c0` AS `customer`, `t2`.`c1` AS `paid` FROM `p1` AS `t2`"
    ),
    ("c1_having", "postgres"): (
        'WITH "p0" ("c0", "c1") AS (SELECT "s0"."customer" AS "c0", COALESCE(CAST(SUM(CASE WHEN "s0"."flag" THEN CAST("s0"."amount" AS pg_catalog.int8) END) AS pg_catalog.int8), 0) AS "c1" FROM "public"."s03 orders" AS "s0" GROUP BY "s0"."customer"), "p1" ("c0", "c1") AS (SELECT "t1"."c0" AS "c0", "t1"."c1" AS "c1" FROM "p0" AS "t1" WHERE ("t1"."c1" >= CAST(0 AS pg_catalog.int8))) SELECT "t2"."c0" AS "customer", "t2"."c1" AS "paid" FROM "p1" AS "t2"'
    ),
    ("c1_having", "mysql"): (
        "WITH `p0` (`c0`, `c1`) AS (SELECT `s0`.`customer` AS `c0`, COALESCE(CASE WHEN SUM(CASE WHEN `s0`.`flag` THEN `s0`.`amount` END) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(CASE WHEN `s0`.`flag` THEN `s0`.`amount` END) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(CASE WHEN `s0`.`flag` THEN `s0`.`amount` END) AS SIGNED) END, 0) AS `c1` FROM `phase66`.`s03 orders` AS `s0` GROUP BY `s0`.`customer`), `p1` (`c0`, `c1`) AS (SELECT `t1`.`c0` AS `c0`, `t1`.`c1` AS `c1` FROM `p0` AS `t1` WHERE (`t1`.`c1` >= CAST(0 AS SIGNED))) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t2`.`c0` AS `customer`, `t2`.`c1` AS `paid` FROM `p1` AS `t2`"
    ),
    ("ctl_t_second_where", "postgres"): (
        'WITH "p0" ("c0", "c1", "c2", "c3", "c4", "c5", "c6", "c7") AS (SELECT "m0"."id" AS "c0", "m0"."customer" AS "c1", "m0"."amount" AS "c2", "m0"."nn" AS "c3", "m0"."flag" AS "c4", "m1"."id" AS "c5", "m1"."order_id" AS "c6", "m1"."qty" AS "c7" FROM "public"."s03 orders" AS "m0" LEFT JOIN "public"."s03 items" AS "m1" ON ("m1"."order_id" = "m0"."id")), "p1" ("c0", "c1", "c2", "c3") AS (SELECT "t0"."c0" AS "c0", "t0"."c1" AS "c1", "t0"."c2" AS "c2", COUNT("t0"."c5") AS "c3" FROM "p0" AS "t0" GROUP BY "t0"."c0", "t0"."c1", "t0"."c2"), "p2" ("c0", "c1", "c2", "c3") AS (SELECT "t1"."c0" AS "c0", "t1"."c1" AS "c1", "t1"."c2" AS "c2", "t1"."c3" AS "c3" FROM "p1" AS "t1"), "p3" ("c0", "c1", "c2", "c3") AS (SELECT "s2"."c0" AS "c0", "s2"."c1" AS "c1", "s2"."c2" AS "c2", "s2"."c3" AS "c3" FROM "p2" AS "s2" WHERE ("s2"."c3" > CAST(0 AS pg_catalog.int8))), "p4" ("c0", "c1", "c2") AS (SELECT "t3"."c1" AS "c0", CAST(SUM(CAST("t3"."c2" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c1", CAST(SUM(CAST("t3"."c3" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c2" FROM "p3" AS "t3" GROUP BY "t3"."c1") SELECT "t4"."c0" AS "customer", "t4"."c1" AS "revenue", "t4"."c2" AS "lines" FROM "p4" AS "t4"'
    ),
    ("ctl_t_second_where", "mysql"): (
        "WITH `p0` (`c0`, `c1`, `c2`, `c3`, `c4`, `c5`, `c6`, `c7`) AS (SELECT `m0`.`id` AS `c0`, `m0`.`customer` AS `c1`, `m0`.`amount` AS `c2`, `m0`.`nn` AS `c3`, `m0`.`flag` AS `c4`, `m1`.`id` AS `c5`, `m1`.`order_id` AS `c6`, `m1`.`qty` AS `c7` FROM `phase66`.`s03 orders` AS `m0` LEFT JOIN `phase66`.`s03 items` AS `m1` ON (`m1`.`order_id` = `m0`.`id`)), `p1` (`c0`, `c1`, `c2`, `c3`) AS (SELECT `t0`.`c0` AS `c0`, `t0`.`c1` AS `c1`, `t0`.`c2` AS `c2`, COUNT(`t0`.`c5`) AS `c3` FROM `p0` AS `t0` GROUP BY `t0`.`c0`, `t0`.`c1`, `t0`.`c2`), `p2` (`c0`, `c1`, `c2`, `c3`) AS (SELECT `t1`.`c0` AS `c0`, `t1`.`c1` AS `c1`, `t1`.`c2` AS `c2`, `t1`.`c3` AS `c3` FROM `p1` AS `t1`), `p3` (`c0`, `c1`, `c2`, `c3`) AS (SELECT `s2`.`c0` AS `c0`, `s2`.`c1` AS `c1`, `s2`.`c2` AS `c2`, `s2`.`c3` AS `c3` FROM `p2` AS `s2` WHERE (`s2`.`c3` > CAST(0 AS SIGNED))), `p4` (`c0`, `c1`, `c2`) AS (SELECT `t3`.`c1` AS `c0`, CASE WHEN SUM(`t3`.`c2`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`t3`.`c2`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`t3`.`c2`) AS SIGNED) END AS `c1`, CASE WHEN SUM(`t3`.`c3`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`t3`.`c3`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`t3`.`c3`) AS SIGNED) END AS `c2` FROM `p3` AS `t3` GROUP BY `t3`.`c1`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t4`.`c0` AS `customer`, `t4`.`c1` AS `revenue`, `t4`.`c2` AS `lines` FROM `p4` AS `t4`"
    ),
    ("t1_upstream_subset", "postgres"): (
        'WITH "p0" ("c0", "c1", "c2", "c3", "c4", "c5", "c6", "c7") AS (SELECT "m0"."id" AS "c0", "m0"."customer" AS "c1", "m0"."amount" AS "c2", "m0"."nn" AS "c3", "m0"."flag" AS "c4", "m1"."id" AS "c5", "m1"."order_id" AS "c6", "m1"."qty" AS "c7" FROM "public"."s03 orders" AS "m0" LEFT JOIN "public"."s03 items" AS "m1" ON ("m1"."order_id" = "m0"."id")), "p1" ("c0", "c1", "c2", "c3") AS (SELECT "t0"."c0" AS "c0", "t0"."c1" AS "c1", "t0"."c2" AS "c2", COUNT("t0"."c5") AS "c3" FROM "p0" AS "t0" GROUP BY "t0"."c0", "t0"."c1", "t0"."c2"), "p2" ("c0", "c1", "c2") AS (SELECT "t1"."c1" AS "c0", "t1"."c2" AS "c1", "t1"."c3" AS "c2" FROM "p1" AS "t1"), "p3" ("c0", "c1", "c2") AS (SELECT "s2"."c0" AS "c0", CAST(SUM(CAST("s2"."c1" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c1", CAST(SUM(CAST("s2"."c2" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c2" FROM "p2" AS "s2" GROUP BY "s2"."c0") SELECT "t3"."c0" AS "customer", "t3"."c1" AS "revenue", "t3"."c2" AS "lines" FROM "p3" AS "t3"'
    ),
    ("t1_upstream_subset", "mysql"): (
        "WITH `p0` (`c0`, `c1`, `c2`, `c3`, `c4`, `c5`, `c6`, `c7`) AS (SELECT `m0`.`id` AS `c0`, `m0`.`customer` AS `c1`, `m0`.`amount` AS `c2`, `m0`.`nn` AS `c3`, `m0`.`flag` AS `c4`, `m1`.`id` AS `c5`, `m1`.`order_id` AS `c6`, `m1`.`qty` AS `c7` FROM `phase66`.`s03 orders` AS `m0` LEFT JOIN `phase66`.`s03 items` AS `m1` ON (`m1`.`order_id` = `m0`.`id`)), `p1` (`c0`, `c1`, `c2`, `c3`) AS (SELECT `t0`.`c0` AS `c0`, `t0`.`c1` AS `c1`, `t0`.`c2` AS `c2`, COUNT(`t0`.`c5`) AS `c3` FROM `p0` AS `t0` GROUP BY `t0`.`c0`, `t0`.`c1`, `t0`.`c2`), `p2` (`c0`, `c1`, `c2`) AS (SELECT `t1`.`c1` AS `c0`, `t1`.`c2` AS `c1`, `t1`.`c3` AS `c2` FROM `p1` AS `t1`), `p3` (`c0`, `c1`, `c2`) AS (SELECT `s2`.`c0` AS `c0`, CASE WHEN SUM(`s2`.`c1`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`s2`.`c1`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`s2`.`c1`) AS SIGNED) END AS `c1`, CASE WHEN SUM(`s2`.`c2`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`s2`.`c2`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`s2`.`c2`) AS SIGNED) END AS `c2` FROM `p2` AS `s2` GROUP BY `s2`.`c0`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t3`.`c0` AS `customer`, `t3`.`c1` AS `revenue`, `t3`.`c2` AS `lines` FROM `p3` AS `t3`"
    ),
    ("t1_wider_orders", "postgres"): (
        'WITH "p0" ("c0", "c1", "c2", "c3", "c4", "c5", "c6", "c7", "c8") AS (SELECT "m0"."id" AS "c0", "m0"."customer" AS "c1", "m0"."amount" AS "c2", "m0"."nn" AS "c3", "m0"."flag" AS "c4", "m0"."note" AS "c5", "m1"."id" AS "c6", "m1"."order_id" AS "c7", "m1"."qty" AS "c8" FROM "public"."s03 orders" AS "m0" LEFT JOIN "public"."s03 items" AS "m1" ON ("m1"."order_id" = "m0"."id")), "p1" ("c0", "c1", "c2", "c3") AS (SELECT "t0"."c0" AS "c0", "t0"."c1" AS "c1", "t0"."c2" AS "c2", COUNT("t0"."c6") AS "c3" FROM "p0" AS "t0" GROUP BY "t0"."c0", "t0"."c1", "t0"."c2"), "p2" ("c0", "c1", "c2", "c3") AS (SELECT "t1"."c0" AS "c0", "t1"."c1" AS "c1", "t1"."c2" AS "c2", "t1"."c3" AS "c3" FROM "p1" AS "t1"), "p3" ("c0", "c1", "c2") AS (SELECT "s2"."c1" AS "c0", CAST(SUM(CAST("s2"."c2" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c1", CAST(SUM(CAST("s2"."c3" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c2" FROM "p2" AS "s2" GROUP BY "s2"."c1") SELECT "t3"."c0" AS "customer", "t3"."c1" AS "revenue", "t3"."c2" AS "lines" FROM "p3" AS "t3"'
    ),
    ("t1_wider_orders", "mysql"): (
        "WITH `p0` (`c0`, `c1`, `c2`, `c3`, `c4`, `c5`, `c6`, `c7`, `c8`) AS (SELECT `m0`.`id` AS `c0`, `m0`.`customer` AS `c1`, `m0`.`amount` AS `c2`, `m0`.`nn` AS `c3`, `m0`.`flag` AS `c4`, `m0`.`note` AS `c5`, `m1`.`id` AS `c6`, `m1`.`order_id` AS `c7`, `m1`.`qty` AS `c8` FROM `phase66`.`s03 orders` AS `m0` LEFT JOIN `phase66`.`s03 items` AS `m1` ON (`m1`.`order_id` = `m0`.`id`)), `p1` (`c0`, `c1`, `c2`, `c3`) AS (SELECT `t0`.`c0` AS `c0`, `t0`.`c1` AS `c1`, `t0`.`c2` AS `c2`, COUNT(`t0`.`c6`) AS `c3` FROM `p0` AS `t0` GROUP BY `t0`.`c0`, `t0`.`c1`, `t0`.`c2`), `p2` (`c0`, `c1`, `c2`, `c3`) AS (SELECT `t1`.`c0` AS `c0`, `t1`.`c1` AS `c1`, `t1`.`c2` AS `c2`, `t1`.`c3` AS `c3` FROM `p1` AS `t1`), `p3` (`c0`, `c1`, `c2`) AS (SELECT `s2`.`c1` AS `c0`, CASE WHEN SUM(`s2`.`c2`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`s2`.`c2`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`s2`.`c2`) AS SIGNED) END AS `c1`, CASE WHEN SUM(`s2`.`c3`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`s2`.`c3`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`s2`.`c3`) AS SIGNED) END AS `c2` FROM `p2` AS `s2` GROUP BY `s2`.`c1`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t3`.`c0` AS `customer`, `t3`.`c1` AS `revenue`, `t3`.`c2` AS `lines` FROM `p3` AS `t3`"
    ),
    ("t2_upstream_subset", "postgres"): (
        'WITH "p0" ("c0", "c1", "c2", "c3", "c4", "c5", "c6", "c7") AS (SELECT "m0"."id" AS "c0", "m0"."customer" AS "c1", "m0"."amount" AS "c2", "m0"."nn" AS "c3", "m0"."flag" AS "c4", "m1"."id" AS "c5", "m1"."order_id" AS "c6", "m1"."qty" AS "c7" FROM "public"."s03 orders" AS "m0" LEFT JOIN "public"."s03 items" AS "m1" ON ("m1"."order_id" = "m0"."id")), "p1" ("c0", "c1", "c2") AS (SELECT "t0"."c0" AS "c0", "t0"."c1" AS "c1", CAST(SUM(CAST("t0"."c7" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c2" FROM "p0" AS "t0" GROUP BY "t0"."c0", "t0"."c1"), "p2" ("c0", "c1") AS (SELECT "t1"."c1" AS "c0", "t1"."c2" AS "c1" FROM "p1" AS "t1"), "p3" ("c0", "c1") AS (SELECT "s2"."c0" AS "c0", CAST(SUM(CAST("s2"."c1" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c1" FROM "p2" AS "s2" GROUP BY "s2"."c0") SELECT "t3"."c0" AS "customer", "t3"."c1" AS "qty" FROM "p3" AS "t3"'
    ),
    ("t2_upstream_subset", "mysql"): (
        "WITH `p0` (`c0`, `c1`, `c2`, `c3`, `c4`, `c5`, `c6`, `c7`) AS (SELECT `m0`.`id` AS `c0`, `m0`.`customer` AS `c1`, `m0`.`amount` AS `c2`, `m0`.`nn` AS `c3`, `m0`.`flag` AS `c4`, `m1`.`id` AS `c5`, `m1`.`order_id` AS `c6`, `m1`.`qty` AS `c7` FROM `phase66`.`s03 orders` AS `m0` LEFT JOIN `phase66`.`s03 items` AS `m1` ON (`m1`.`order_id` = `m0`.`id`)), `p1` (`c0`, `c1`, `c2`) AS (SELECT `t0`.`c0` AS `c0`, `t0`.`c1` AS `c1`, CASE WHEN SUM(`t0`.`c7`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`t0`.`c7`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`t0`.`c7`) AS SIGNED) END AS `c2` FROM `p0` AS `t0` GROUP BY `t0`.`c0`, `t0`.`c1`), `p2` (`c0`, `c1`) AS (SELECT `t1`.`c1` AS `c0`, `t1`.`c2` AS `c1` FROM `p1` AS `t1`), `p3` (`c0`, `c1`) AS (SELECT `s2`.`c0` AS `c0`, CASE WHEN SUM(`s2`.`c1`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`s2`.`c1`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`s2`.`c1`) AS SIGNED) END AS `c1` FROM `p2` AS `s2` GROUP BY `s2`.`c0`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t3`.`c0` AS `customer`, `t3`.`c1` AS `qty` FROM `p3` AS `t3`"
    ),
    ("t2_extra_upstream_count", "postgres"): (
        'WITH "p0" ("c0", "c1", "c2", "c3", "c4", "c5", "c6", "c7") AS (SELECT "m0"."id" AS "c0", "m0"."customer" AS "c1", "m0"."amount" AS "c2", "m0"."nn" AS "c3", "m0"."flag" AS "c4", "m1"."id" AS "c5", "m1"."order_id" AS "c6", "m1"."qty" AS "c7" FROM "public"."s03 orders" AS "m0" LEFT JOIN "public"."s03 items" AS "m1" ON ("m1"."order_id" = "m0"."id")), "p1" ("c0", "c1", "c2", "c3") AS (SELECT "t0"."c0" AS "c0", "t0"."c1" AS "c1", CAST(SUM(CAST("t0"."c7" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c2", COUNT(*) AS "c3" FROM "p0" AS "t0" GROUP BY "t0"."c0", "t0"."c1"), "p2" ("c0", "c1", "c2", "c3") AS (SELECT "t1"."c0" AS "c0", "t1"."c1" AS "c1", "t1"."c2" AS "c2", "t1"."c3" AS "c3" FROM "p1" AS "t1"), "p3" ("c0", "c1") AS (SELECT "s2"."c1" AS "c0", CAST(SUM(CAST("s2"."c2" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c1" FROM "p2" AS "s2" GROUP BY "s2"."c1") SELECT "t3"."c0" AS "customer", "t3"."c1" AS "qty" FROM "p3" AS "t3"'
    ),
    ("t2_extra_upstream_count", "mysql"): (
        "WITH `p0` (`c0`, `c1`, `c2`, `c3`, `c4`, `c5`, `c6`, `c7`) AS (SELECT `m0`.`id` AS `c0`, `m0`.`customer` AS `c1`, `m0`.`amount` AS `c2`, `m0`.`nn` AS `c3`, `m0`.`flag` AS `c4`, `m1`.`id` AS `c5`, `m1`.`order_id` AS `c6`, `m1`.`qty` AS `c7` FROM `phase66`.`s03 orders` AS `m0` LEFT JOIN `phase66`.`s03 items` AS `m1` ON (`m1`.`order_id` = `m0`.`id`)), `p1` (`c0`, `c1`, `c2`, `c3`) AS (SELECT `t0`.`c0` AS `c0`, `t0`.`c1` AS `c1`, CASE WHEN SUM(`t0`.`c7`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`t0`.`c7`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`t0`.`c7`) AS SIGNED) END AS `c2`, COUNT(*) AS `c3` FROM `p0` AS `t0` GROUP BY `t0`.`c0`, `t0`.`c1`), `p2` (`c0`, `c1`, `c2`, `c3`) AS (SELECT `t1`.`c0` AS `c0`, `t1`.`c1` AS `c1`, `t1`.`c2` AS `c2`, `t1`.`c3` AS `c3` FROM `p1` AS `t1`), `p3` (`c0`, `c1`) AS (SELECT `s2`.`c1` AS `c0`, CASE WHEN SUM(`s2`.`c2`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`s2`.`c2`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`s2`.`c2`) AS SIGNED) END AS `c1` FROM `p2` AS `s2` GROUP BY `s2`.`c1`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t3`.`c0` AS `customer`, `t3`.`c1` AS `qty` FROM `p3` AS `t3`"
    ),
    ("ctl_t_third_level", "postgres"): (
        'WITH "p0" ("c0", "c1", "c2", "c3", "c4", "c5", "c6", "c7") AS (SELECT "m0"."id" AS "c0", "m0"."customer" AS "c1", "m0"."amount" AS "c2", "m0"."nn" AS "c3", "m0"."flag" AS "c4", "m1"."id" AS "c5", "m1"."order_id" AS "c6", "m1"."qty" AS "c7" FROM "public"."s03 orders" AS "m0" LEFT JOIN "public"."s03 items" AS "m1" ON ("m1"."order_id" = "m0"."id")), "p1" ("c0", "c1", "c2") AS (SELECT "t0"."c0" AS "c0", "t0"."c1" AS "c1", CAST(SUM(CAST("t0"."c7" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c2" FROM "p0" AS "t0" GROUP BY "t0"."c0", "t0"."c1"), "p2" ("c0", "c1", "c2") AS (SELECT "t1"."c0" AS "c0", "t1"."c1" AS "c1", "t1"."c2" AS "c2" FROM "p1" AS "t1"), "p3" ("c0", "c1") AS (SELECT "s2"."c1" AS "c0", CAST(SUM(CAST("s2"."c2" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c1" FROM "p2" AS "s2" GROUP BY "s2"."c1"), "p4" ("c0", "c1") AS (SELECT "t3"."c0" AS "c0", "t3"."c1" AS "c1" FROM "p3" AS "t3"), "p5" ("c0") AS (SELECT CAST(SUM(CAST("s3"."c1" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c0" FROM "p4" AS "s3") SELECT "t5"."c0" AS "all_qty" FROM "p5" AS "t5"'
    ),
    ("ctl_t_third_level", "mysql"): (
        "WITH `p0` (`c0`, `c1`, `c2`, `c3`, `c4`, `c5`, `c6`, `c7`) AS (SELECT `m0`.`id` AS `c0`, `m0`.`customer` AS `c1`, `m0`.`amount` AS `c2`, `m0`.`nn` AS `c3`, `m0`.`flag` AS `c4`, `m1`.`id` AS `c5`, `m1`.`order_id` AS `c6`, `m1`.`qty` AS `c7` FROM `phase66`.`s03 orders` AS `m0` LEFT JOIN `phase66`.`s03 items` AS `m1` ON (`m1`.`order_id` = `m0`.`id`)), `p1` (`c0`, `c1`, `c2`) AS (SELECT `t0`.`c0` AS `c0`, `t0`.`c1` AS `c1`, CASE WHEN SUM(`t0`.`c7`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`t0`.`c7`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`t0`.`c7`) AS SIGNED) END AS `c2` FROM `p0` AS `t0` GROUP BY `t0`.`c0`, `t0`.`c1`), `p2` (`c0`, `c1`, `c2`) AS (SELECT `t1`.`c0` AS `c0`, `t1`.`c1` AS `c1`, `t1`.`c2` AS `c2` FROM `p1` AS `t1`), `p3` (`c0`, `c1`) AS (SELECT `s2`.`c1` AS `c0`, CASE WHEN SUM(`s2`.`c2`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`s2`.`c2`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`s2`.`c2`) AS SIGNED) END AS `c1` FROM `p2` AS `s2` GROUP BY `s2`.`c1`), `p4` (`c0`, `c1`) AS (SELECT `t3`.`c0` AS `c0`, `t3`.`c1` AS `c1` FROM `p3` AS `t3`), `p5` (`c0`) AS (SELECT CASE WHEN SUM(`s3`.`c1`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`s3`.`c1`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`s3`.`c1`) AS SIGNED) END AS `c0` FROM `p4` AS `s3`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t5`.`c0` AS `all_qty` FROM `p5` AS `t5`"
    ),
    ("t1_third_level", "postgres"): (
        'WITH "p0" ("c0", "c1", "c2", "c3", "c4", "c5", "c6", "c7") AS (SELECT "m0"."id" AS "c0", "m0"."customer" AS "c1", "m0"."amount" AS "c2", "m0"."nn" AS "c3", "m0"."flag" AS "c4", "m1"."id" AS "c5", "m1"."order_id" AS "c6", "m1"."qty" AS "c7" FROM "public"."s03 orders" AS "m0" LEFT JOIN "public"."s03 items" AS "m1" ON ("m1"."order_id" = "m0"."id")), "p1" ("c0", "c1", "c2", "c3") AS (SELECT "t0"."c0" AS "c0", "t0"."c1" AS "c1", "t0"."c2" AS "c2", COUNT("t0"."c5") AS "c3" FROM "p0" AS "t0" GROUP BY "t0"."c0", "t0"."c1", "t0"."c2"), "p2" ("c0", "c1", "c2", "c3") AS (SELECT "t1"."c0" AS "c0", "t1"."c1" AS "c1", "t1"."c2" AS "c2", "t1"."c3" AS "c3" FROM "p1" AS "t1"), "p3" ("c0", "c1", "c2") AS (SELECT "s2"."c1" AS "c0", CAST(SUM(CAST("s2"."c2" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c1", CAST(SUM(CAST("s2"."c3" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c2" FROM "p2" AS "s2" GROUP BY "s2"."c1"), "p4" ("c0", "c1", "c2") AS (SELECT "t3"."c0" AS "c0", "t3"."c1" AS "c1", "t3"."c2" AS "c2" FROM "p3" AS "t3"), "p5" ("c0", "c1") AS (SELECT CAST(SUM(CAST("s3"."c1" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c0", CAST(SUM(CAST("s3"."c2" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c1" FROM "p4" AS "s3") SELECT "t5"."c0" AS "x", "t5"."c1" AS "y" FROM "p5" AS "t5"'
    ),
    ("t1_third_level", "mysql"): (
        "WITH `p0` (`c0`, `c1`, `c2`, `c3`, `c4`, `c5`, `c6`, `c7`) AS (SELECT `m0`.`id` AS `c0`, `m0`.`customer` AS `c1`, `m0`.`amount` AS `c2`, `m0`.`nn` AS `c3`, `m0`.`flag` AS `c4`, `m1`.`id` AS `c5`, `m1`.`order_id` AS `c6`, `m1`.`qty` AS `c7` FROM `phase66`.`s03 orders` AS `m0` LEFT JOIN `phase66`.`s03 items` AS `m1` ON (`m1`.`order_id` = `m0`.`id`)), `p1` (`c0`, `c1`, `c2`, `c3`) AS (SELECT `t0`.`c0` AS `c0`, `t0`.`c1` AS `c1`, `t0`.`c2` AS `c2`, COUNT(`t0`.`c5`) AS `c3` FROM `p0` AS `t0` GROUP BY `t0`.`c0`, `t0`.`c1`, `t0`.`c2`), `p2` (`c0`, `c1`, `c2`, `c3`) AS (SELECT `t1`.`c0` AS `c0`, `t1`.`c1` AS `c1`, `t1`.`c2` AS `c2`, `t1`.`c3` AS `c3` FROM `p1` AS `t1`), `p3` (`c0`, `c1`, `c2`) AS (SELECT `s2`.`c1` AS `c0`, CASE WHEN SUM(`s2`.`c2`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`s2`.`c2`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`s2`.`c2`) AS SIGNED) END AS `c1`, CASE WHEN SUM(`s2`.`c3`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`s2`.`c3`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`s2`.`c3`) AS SIGNED) END AS `c2` FROM `p2` AS `s2` GROUP BY `s2`.`c1`), `p4` (`c0`, `c1`, `c2`) AS (SELECT `t3`.`c0` AS `c0`, `t3`.`c1` AS `c1`, `t3`.`c2` AS `c2` FROM `p3` AS `t3`), `p5` (`c0`, `c1`) AS (SELECT CASE WHEN SUM(`s3`.`c1`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`s3`.`c1`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`s3`.`c1`) AS SIGNED) END AS `c0`, CASE WHEN SUM(`s3`.`c2`) > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(`s3`.`c2`) < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(SUM(`s3`.`c2`) AS SIGNED) END AS `c1` FROM `p4` AS `s3`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t5`.`c0` AS `x`, `t5`.`c1` AS `y` FROM `p5` AS `t5`"
    ),
}
# T-1's `0` is a literal that bind_safe_literals binds, so the form opens
# under preserve_literals alone: under bind_safe_literals it is a bind-safe `?`
# (MC G5's), MySQL keeps main's blockers (the list's control)
# and PostgreSQL emits main's SQL with the literal bound, this SQL.
S03N_BOUND_SQL = {
    "ctl_t_second_where": (
        'WITH "p0" ("c0", "c1", "c2", "c3", "c4", "c5", "c6", "c7") AS (SELECT "m0"."id" AS "c0", "m0"."customer" AS "c1", "m0"."amount" AS "c2", "m0"."nn" AS "c3", "m0"."flag" AS "c4", "m1"."id" AS "c5", "m1"."order_id" AS "c6", "m1"."qty" AS "c7" FROM "public"."s03 orders" AS "m0" LEFT JOIN "public"."s03 items" AS "m1" ON ("m1"."order_id" = "m0"."id")), "p1" ("c0", "c1", "c2", "c3") AS (SELECT "t0"."c0" AS "c0", "t0"."c1" AS "c1", "t0"."c2" AS "c2", COUNT("t0"."c5") AS "c3" FROM "p0" AS "t0" GROUP BY "t0"."c0", "t0"."c1", "t0"."c2"), "p2" ("c0", "c1", "c2", "c3") AS (SELECT "t1"."c0" AS "c0", "t1"."c1" AS "c1", "t1"."c2" AS "c2", "t1"."c3" AS "c3" FROM "p1" AS "t1"), "p3" ("c0", "c1", "c2", "c3") AS (SELECT "s2"."c0" AS "c0", "s2"."c1" AS "c1", "s2"."c2" AS "c2", "s2"."c3" AS "c3" FROM "p2" AS "s2" WHERE ("s2"."c3" > CAST($1 AS pg_catalog.int8))), "p4" ("c0", "c1", "c2") AS (SELECT "t3"."c1" AS "c0", CAST(SUM(CAST("t3"."c2" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c1", CAST(SUM(CAST("t3"."c3" AS pg_catalog.int8)) AS pg_catalog.int8) AS "c2" FROM "p3" AS "t3" GROUP BY "t3"."c1") SELECT "t4"."c0" AS "customer", "t4"."c1" AS "revenue", "t4"."c2" AS "lines" FROM "p4" AS "t4"'
    ),
}


# MC E4B: each chain's tables (its PREREG World), as (source, shape, relation,
# fields as (name, kind, nullable, Text width)); a column is its field's name.
E4B_TABLES = {
    "b": (
        (
            "bsrc",
            "BRow",
            "phase77 bsrc",
            (
                ("id", "int8", False, None),
                ("x", "double", True, None),
                ("y", "double", False, None),
            ),
        ),
    ),
    "c": (
        (
            "csrc",
            "CRow",
            "phase77 csrc",
            (
                ("id", "int8", False, None),
                ("g", "int8", False, None),
                ("x", "double", True, None),
                ("y", "double", False, None),
                ("w", "double", True, None),
                ("v", "double", False, None),
                ("u", "double", True, None),
                ("kn", "text", False, 64),
            ),
        ),
    ),
    "j": tuple(
        (
            name,
            "JRow",
            "phase77 " + name,
            (
                ("id", "int8", False, None),
                ("v", "double", True, None),
                ("kn", "text", False, 64),
                ("kw", "text", False, 1000),
            ),
        )
        for name in ("f6o", "f6i")
    ),
}


def _e4b_world(chain, directory, target, body, policy):
    """``body`` after the chain's shapes and sources (E4B_TABLES), with exact
    identifier case and the native parameter protocol; a
    dict ``body`` maps module paths to their text, main.pietto's after the
    shapes and sources."""
    contract = json.loads(parameterized_fixture(target, "", protocol=True)["contract"])
    base = contract["sources"][0]
    text = next(field for field in base["fields"] if field["name"] == "text")
    wide, double = (
        ("pg_int8", "pg_float8") if target == "postgres" else ("my_bigint", "my_double")
    )
    kinds = {
        "int8": {
            "storage": {"kind": wide},
            "domain": {
                "kind": "int_range",
                "min": str(-(1 << 63)),
                "max": str((1 << 63) - 1),
            },
        },
        "double": {
            "storage": {"kind": double},
            "domain": {"kind": "finite_float", "format": "binary64"},
        },
    }
    header, sources = "", []
    for name, shape, relation, fields in E4B_TABLES[chain]:
        if f"shape {shape}:\n" not in header:
            header += f"shape {shape}:\n" + "".join(
                f"    {field}: "
                f"{dict(int8='Int', double='Float', text='Text')[kind]}"
                f"{' | None' if nullable else ''}\n"
                for field, kind, nullable, _ in fields
            )
        header += f'source {name}: {shape} = {target}.table("{name}.locator")\n'
        source = deepcopy(base)
        source["selector"]["name"] = name
        source["relation"] = {**source["relation"], "name": relation}
        source["fields"] = []
        for ordinal, (field, kind, nullable, width) in enumerate(fields):
            representation: dict[str, Any] = deepcopy(text["representation"])
            if kind == "text":
                representation["domain"]["max_characters"] = width
                if "length" in representation["storage"]:
                    representation["storage"]["length"] = width
            else:
                representation = dict(kinds[kind])
            representation["nullable"] = nullable
            source["fields"].append(
                {
                    "ordinal": ordinal,
                    "name": field,
                    "column": field,
                    "representation": representation,
                }
            )
        sources.append(source)
    contract["sources"] = sources
    files = dict(body) if type(body) is dict else {"main.pietto": body}
    files["main.pietto"] = header + files.get("main.pietto", "")
    return compile_case(directory, files, encoded(contract).decode(), policy)


def e4bc_world(directory, target, body, policy="preserve_literals"):
    """``body`` over chain C's source `csrc` (E4B_TABLES)."""
    return _e4b_world("c", directory, target, body, policy)

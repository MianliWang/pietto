"""LATERAL JOIN of a let with capture lines: emission, requirements, verifiers.

Phase70 S12 (D70.03): a JOIN of the declaration body whose target is a let with
capture lines reads it LATERAL. The let is never a CTE: it is the derived
relation of that JOIN's right input, `<KIND> JOIN LATERAL (<let>) AS m<n>`,
whose correlated references name the JOIN's own left input alias and column.
Every capture-free block stays a top-level CTE and an INNER JOIN keeps its
authored ON (`on True` for a pure LATERAL); a LEFT JOIN (S13) keeps every left
row and null-extends the let's columns. Each artifact below is produced by the
installed emission path from an ordinary authored project.
"""

from __future__ import annotations

import json
import re
from pathlib import Path

import pytest

import _pietto_sql_emission as probe
import _pietto_sql_emission_public as emission_public

TARGETS = ("postgres", "mysql")
LET = """query result:
    let m:
        capture lhs
        from rhs
        where rhs.key == lhs.key
        select:
            id
            v = rhs.key
    from lhs
"""


# An entry query with parameters may also read a table that joins a let with
# capture lines LATERAL and reads another by exists: both inline lets'
# literals render in that table's CTEs first, then the parameter, which
# PostgreSQL reuses ($3) and MySQL repeats (?).
PARAMETER_OVER_LATERAL = """table t:
    let later:
        capture lhs
        from rhs
        where rhs.id > lhs.id and rhs.id > 6
        select:
            later_id = id
    let matched:
        capture lhs
        from rhs
        where rhs.key == lhs.key and rhs.id > 5
        select:
            id
    from lhs
    let l = later
    cross join l
    where exists matched
    select:
        id = lhs.id
        later_id = l.later_id
query result(cut: Int):
    from t
    where id > cut and later_id != cut
    select:
        a = id
"""
PARAMETER_OVER_LATERAL_SQL = {
    "postgres": (
        'WITH "p0" ("c0", "c1", "c2") AS (SELECT "m0"."order.id" AS "c0", '
        '"m0"."key value" AS "c1", "m1"."c0" AS "c2" FROM "public"."phase66 lhs é" '
        'AS "m0" CROSS JOIN LATERAL (SELECT "t1"."c0" AS "c0" FROM (SELECT '
        '"s0"."order.id" AS "c0", "s0"."key value" AS "c1" FROM '
        '"public"."phase66 rhs é" AS "s0" WHERE (("s0"."order.id" > '
        '"m0"."order.id") AND ("s0"."order.id" > CAST($1 AS '
        'pg_catalog.int8)))) AS "t1") AS "m1"), "p1" ("c0", "c1", "c2") AS '
        '(SELECT "t0"."c0" AS "c0", "t0"."c1" AS "c1", "t0"."c2" AS "c2" FROM '
        '"p0" AS "t0" WHERE EXISTS (SELECT 1 FROM (SELECT "t3"."c0" AS "c0" '
        'FROM (SELECT "s1"."order.id" AS "c0", "s1"."key value" AS "c1" FROM '
        '"public"."phase66 rhs é" AS "s1" WHERE (("s1"."key value" = '
        '"t0"."c1") AND ("s1"."order.id" > CAST($2 AS pg_catalog.int8)))) AS '
        '"t3") AS "e0")), "p2" ("c0", "c1") AS (SELECT "t5"."c0" AS "c0", '
        '"t5"."c2" AS "c1" FROM "p1" AS "t5"), "p3" ("c0", "c1") AS (SELECT '
        '"s4"."c0" AS "c0", "s4"."c1" AS "c1" FROM "p2" AS "s4" WHERE '
        '(("s4"."c0" > CAST($3 AS pg_catalog.int8)) AND ("s4"."c1" <> CAST($3 '
        'AS pg_catalog.int8)))) SELECT "t7"."c0" AS "a" FROM "p3" AS "t7"'
    ),
    "mysql": (
        "WITH `p0` (`c0`, `c1`, `c2`) AS (SELECT `m0`.`order.id` AS `c0`, "
        "`m0`.`key value` AS `c1`, `m1`.`c0` AS `c2` FROM `phase66`.`phase66 lhs é` "
        "AS `m0` CROSS JOIN LATERAL (SELECT `t1`.`c0` AS `c0` FROM (SELECT "
        "`s0`.`order.id` AS `c0`, `s0`.`key value` AS `c1` FROM "
        "`phase66`.`phase66 rhs é` AS `s0` WHERE ((`s0`.`order.id` > "
        "`m0`.`order.id`) AND (`s0`.`order.id` > CAST(? AS SIGNED)))) AS "
        "`t1`) AS `m1`), `p1` (`c0`, `c1`, `c2`) AS (SELECT `t0`.`c0` AS "
        "`c0`, `t0`.`c1` AS `c1`, `t0`.`c2` AS `c2` FROM `p0` AS `t0` WHERE "
        "EXISTS (SELECT 1 FROM (SELECT `t3`.`c0` AS `c0` FROM (SELECT "
        "`s1`.`order.id` AS `c0`, `s1`.`key value` AS `c1` FROM "
        "`phase66`.`phase66 rhs é` AS `s1` WHERE ((`s1`.`key value` = "
        "`t0`.`c1`) AND (`s1`.`order.id` > CAST(? AS SIGNED)))) AS `t3`) AS "
        "`e0`)), `p2` (`c0`, `c1`) AS (SELECT `t5`.`c0` AS `c0`, `t5`.`c2` AS "
        "`c1` FROM `p1` AS `t5`), `p3` (`c0`, `c1`) AS (SELECT `s4`.`c0` AS "
        "`c0`, `s4`.`c1` AS `c1` FROM `p2` AS `s4` WHERE ((`s4`.`c0` > CAST(? "
        "AS SIGNED)) AND (`s4`.`c1` <> CAST(? AS SIGNED)))) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on,index_merge_intersection=off') */ `t7`.`c0` "
        "AS `a` FROM `p3` AS `t7`"
    ),
}


@pytest.mark.parametrize("target", TARGETS)
def test_an_entry_query_with_parameters_reads_a_table_with_a_lateral_let(
    tmp_path: Path, target: str
) -> None:
    item = probe.join_witness(
        target, PARAMETER_OVER_LATERAL, policy="bind_safe_literals"
    )
    _, outcome = probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    document = json.loads(outcome)
    assert document["status"] == "VERIFIED", document
    assert document["sql"] == PARAMETER_OVER_LATERAL_SQL[target]
    assert [
        (ordinal, use["server_index"])
        for ordinal, use in enumerate(document["parameter_uses"])
    ] == [(0, 1), (1, 2), (2, 3), (3, 3 if target == "postgres" else 4)]


# Phase70 S12: a let joined LATERAL may end in ORDER BY and LIMIT, a top-k per
# left row. They stay inside that JOIN's derived relation as one more unnamed
# body over the let's projection, so every left row, duplicates included, gets
# its own first rows; an ORDER BY input the let does not select is carried as a
# hidden column of the projection, as for any result body.
TOP_K = LET.replace(
    "            v = rhs.key\n",
    "            v = rhs.key\n        order by:\n            key desc\n            id\n"
    "        limit 2\n",
)
TOP_K_SHAPES = {
    "cross": TOP_K
    + "    let m1 = m\n    cross join m1\n"
    + "    select:\n        a = lhs.id\n        b = m1.v\n",
    "inner": TOP_K
    + "    let m1 = m\n    inner join m1 on True\n"
    + "    select:\n        a = lhs.id\n        b = m1.v\n",
    "left": TOP_K
    + "    let m1 = m\n    left join m1 on m1.id > 3\n"
    + "    select:\n        a = lhs.id\n        b = m1.v\n        c = m1.id\n",
}


def _top_k(tmp_path: Path, target: str, kind: str, policy="bind_safe_literals"):
    item = probe.join_witness(target, TOP_K_SHAPES[kind], policy=policy)
    return probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )


# MySQL counts the left rows that a CROSS or INNER JOIN drops against a LIMIT above it,
# unless a condition reads the right input. It merges a let into its JOIN, conditions and
# all, but one with LIMIT and one with a column that reads a subquery beside a field: the
# JOIN of these tests a column, and the second needs a LIMIT to keep conditions out of it.
ROW_TEST = " WHERE NULLIF(`m1`.`c0`, `m1`.`c0`) IS NULL"
EVERY_ROW = " LIMIT 18446744073709551615) AS `m1`"


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("kind", TOP_K_SHAPES)
@pytest.mark.parametrize(
    ("value", "limit", "kept", "every"),
    [
        ("rhs.key", True, True, False),
        ("rhs.key", False, False, False),
        ("exists known", False, False, False),
        ("rhs.key in known", False, True, True),
        ("rhs.key if exists known else 1", False, True, True),
        ("rhs.key in known", True, True, False),
        ('lpad("a", sign(rhs.key) * 3, "0")', False, True, True),
    ],
)
def test_a_mysql_join_tests_a_row_of_a_let_that_mysql_keeps_apart(
    tmp_path: Path,
    target: str,
    kind: str,
    value: str,
    limit: bool,
    kept: bool,
    every: bool,
) -> None:
    body = TOP_K_SHAPES[kind].replace("v = rhs.key\n", f"v = {value}\n")
    if not limit:
        body = body.replace("        limit 2\n", "")
    known = "table known:\n    from lhs\n    select id\n"
    item = probe.join_witness(target, known + body)
    _, raw = probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    document = json.loads(raw)
    assert document["status"] == "VERIFIED", document
    mysql = target == "mysql"
    assert document["sql"].count(EVERY_ROW) == (mysql and every)
    assert document["sql"].count(f"{ROW_TEST})") == (mysql and kept and kind != "left")
    if "lpad" not in value:  # which the decoder does not read
        assert emission_public.decode_public(raw) == document


# MySQL fills the table of `m` again for each row before it: a LATERAL let with a limit.
_FIRST = TOP_K.partition("    from lhs\n")[0].removeprefix("query result:\n")
_JOIN_M = "    let m1 = m\n    left join m1 on True\n"
_RHS = "    let j = rhs\n    {} join j on j.id == lhs.id\n"
_READ = "    select:\n        a = lhs.id\n        b = m1.v\n"
_FILLED = f"""table filled:
{_FIRST}    from lhs
{_JOIN_M}    select:
        id = lhs.id
        v = m1.v
"""


def _over(relation: str) -> str:
    """A query with the let over ``relation``, which it reads in place of lhs."""
    return f"query result:\n{_FIRST}    from lhs\n{_JOIN_M}{_READ}".replace(
        "lhs", relation
    )


_ORDER = "        order by:\n            key desc\n            id\n"
_IDS = "table ids:\n    from rhs\n    select id\n"
# `filled` without a choice among tied rows: a value of its let reads a relation.
_TESTING = _IDS + _FILLED.replace(_ORDER + "        limit 2\n", "").replace(
    "v = rhs.key", "v = id in ids"
).replace("v = m1.v", "v = m1.id")
# With an INNER JOIN of the let, which MySQL may run once per outer row.
_FILLED_IN = _FILLED.replace("left join m1", "inner join m1")
_FILLED_IDS = f"{_FILLED_IN}table ids:\n    from filled\n    select id\n"
_KEYS = (
    _FILLED.replace(_JOIN_M, _RHS.format("left") + _JOIN_M).replace(
        "        v = m1.v\n", "        v = m1.v\n        key = j.key\n"
    )
    + "table keys:\n    from filled\n    select key\n"
)
# A let whose WHERE reads `ids`, and the JOIN of it.
_NEAR = """query result:
    let near:
        capture lhs
        from rhs
        where rhs.key == lhs.key and rhs.id in ids
        select id
{}    from lhs
    let n = near
    {} join n on True
    select:
        a = lhs.id
        b = n.id
"""
_ORDERED = "        order by id\n        limit 2\n"


def _joins(count: int) -> str:
    return "".join(
        f"    let j{n} = rhs\n    left join j{n} on j{n}.id == lhs.id\n"
        for n in range(count)
    )


_TESTED = "    where j0.key > 1 and j1.key > 1 and j2.key > 1\n"

# A program, and how many of its SQL's relations MySQL keeps apart by a HAVING TRUE and by
# the LIMIT that keeps every row.
_APART = {
    "inner": (
        f"query result:\n{_FIRST}    from lhs\n{_RHS.format('inner')}{_JOIN_M}{_READ}",
        (1, 0),
    ),
    "left": (
        f"query result:\n{_FIRST}    from lhs\n{_RHS.format('left')}{_JOIN_M}{_READ}",
        (0, 0),
    ),
    "inner after it": (
        f"query result:\n{_FIRST}    from lhs\n{_JOIN_M}{_RHS.format('inner')}{_READ}",
        (1, 0),
    ),
    "a let that MySQL merges": (
        f"query result:\n{_FIRST}    from lhs\n{_RHS.format('inner')}{_JOIN_M}{_READ}".replace(
            "        limit 2\n", ""
        ),
        (0, 0),
    ),
    # MySQL makes an INNER JOIN of a LEFT JOIN whose row without a match a later condition
    # drops, and the LIMIT keeps that condition out of the LEFT JOIN.
    "left, then a condition on it": (
        f"query result:\n{_FIRST}    from lhs\n{_RHS.format('left')}{_JOIN_M}"
        f"    where j.key > 1\n{_READ}",
        (0, 1),
    ),
    "a left after it, then a condition on it": (
        f"query result:\n{_FIRST}    from lhs\n{_JOIN_M}{_RHS.format('left')}"
        f"    where j.key > 1\n{_READ}",
        (1, 0),
    ),
    "left, then another condition": (
        f"query result:\n{_FIRST}    from lhs\n{_RHS.format('left')}{_JOIN_M}"
        f"    where lhs.key > 1\n{_READ}",
        (0, 0),
    ),
    "an any after it": (
        f"{_FILLED}query result:\n    from filled\n"
        "    where any(j.id == filled.id for j in rhs)\n    select b = v\n",
        (1, 0),
    ),
    "a not any after it": (
        f"{_FILLED}query result:\n    from filled\n"
        "    where not any(j.id == filled.id for j in rhs)\n    select b = v\n",
        (0, 0),
    ),
    "an in after it": (
        f"table ids:\n    from rhs\n    select id\nquery result:\n{_FIRST}"
        f"    from lhs\n{_JOIN_M}    where lhs.id in ids\n{_READ}",
        (1, 0),
    ),
    "a relation with an any": (
        "table some:\n    from lhs\n    where any(j.id == lhs.id for j in rhs)\n"
        f"    select:\n        id\n        key\n{_over('some')}",
        (1, 0),
    ),
    "a relation with a not any": (
        "table none:\n    from lhs\n    where not any(j.id == lhs.id for j in rhs)\n"
        f"    select:\n        id\n        key\n{_over('none')}",
        (0, 0),
    ),
    "a relation with an any and groups": (
        "table some:\n    from lhs\n    where any(j.id == lhs.id for j in rhs)\n"
        "    group by:\n        lhs.id\n    select:\n        id = lhs.id\n"
        f"        key = max(lhs.key)\n{_over('some')}",
        (0, 0),
    ),
    "in a relation that a join reads": (
        f"{_FILLED}query result:\n    from lhs\n"
        "    inner join filled on filled.id == lhs.id\n    select b = filled.v\n",
        (1, 0),
    ),
    "in a relation that a left join reads": (
        f"{_FILLED}query result:\n    from lhs\n"
        "    left join filled on filled.id == lhs.id\n    select b = filled.v\n",
        (0, 0),
    ),
    # Its JOIN picks among tied rows, so MySQL computes it once and reads it by its name.
    "in a relation that is read three times": (
        f"{_FILLED}query result:\n    from filled\n    let f = filled\n"
        "    inner join f on f.id == filled.id\n    let g = filled\n"
        "    inner join g on g.id == filled.id\n    select b = g.v\n",
        (0, 2),
    ),
    "in a relation that is read six times": (
        _FILLED
        + "".join(
            f"table t{n}:\n    from filled\n    let j = rhs\n"
            f"    inner join j on j.id == filled.id\n    where filled.id > {n}\n"
            "    select v = filled.v\n"
            for n in range(6)
        )
        + f"table every:\n    union all {', '.join(f't{n}' for n in range(6))}\n"
        "query result:\n    from every\n    select b = v\n",
        (0, 2),
    ),
    # The let itself ends in the second LIMIT, as a value of it reads both a field and a
    # relation: MySQL does not merge it.
    "a let without a limit that reads a relation": (
        _IDS
        + f"query result:\n{_FIRST}    from lhs\n{_RHS.format('inner')}{_JOIN_M}"
        f"{_READ}".replace(_ORDER + "        limit 2\n", "").replace(
            "v = rhs.key", "v = id in ids"
        ),
        (1, 1),
    ),
    # MySQL would compute the captured field for a row that the LEFT JOIN fills with NULL, and
    # no other column of the let tells that row.
    "a let without a limit that a left join reads for a captured field": (
        f"query result:\n{_FIRST}    from lhs\n{_RHS.format('inner')}{_JOIN_M}"
        f"{_READ}".replace(_ORDER + "        limit 2\n", "").replace(
            "id\n            v = rhs.key", "v = lhs.key"
        ),
        (1, 1),
    ),
    # No HAVING can follow an ORDER BY.
    "in a relation with an order by": (
        f"{_FILLED}    order by:\n        lhs.id\nquery result:\n    from lhs\n"
        "    inner join filled on filled.id == lhs.id\n    select b = filled.v\n",
        (0, 1),
    ),
    "in the any of an inner join": (
        f"{_FILLED}query result:\n    from lhs\n    let j = rhs\n"
        "    inner join j on j.id == lhs.id and any(f.id == lhs.id for f in filled)\n"
        "    select b = j.id\n",
        (1, 0),
    ),
    "in the any of an any": (
        f"{_FILLED_IN}query result:\n    from lhs\n    where any(\n"
        "        j.id == lhs.id and any(f.id == j.id for f in filled) for j in rhs\n"
        "    )\n    select b = lhs.id\n",
        (1, 0),
    ),
    # Under the RIGHT JOIN MySQL makes no semijoin of the outer `any`, but one of the inner.
    "beside the any of an any before a right join": (
        f"{_FILLED_IN}query result:\n    from lhs\n    let r = rhs\n    where any(\n"
        "        f.id == lhs.id and any(j.id == f.id for j in rhs) for f in filled\n"
        "    )\n    right join r on r.id == lhs.id\n    select b = r.id\n",
        (1, 0),
    ),
    "in the in of a let": (_FILLED_IDS + _NEAR.format("", "inner"), (1, 0)),
    "in the in of a let with a limit": (
        _FILLED_IDS + _NEAR.format(_ORDERED, "inner"),
        (1, 0),
    ),
    # MySQL makes no semijoin of an `in` under a LEFT JOIN.
    "in the in of a let with a limit that a left join reads": (
        _FILLED_IDS + _NEAR.format(_ORDERED, "left"),
        (0, 0),
    ),
    # The condition of an `in` drops the rows without a match of the LEFT JOIN whose column it
    # compares, and that of an `in` in a SELECT may.
    "in an in over a column of a left join": (
        f"{_KEYS}query result:\n    from rhs\n    where 3 in keys\n    select b = id\n",
        (0, 1),
    ),
    "in an in of a select over a column of a left join": (
        f"{_KEYS}query result:\n    from rhs\n    select b = 3 in keys\n",
        (0, 1),
    ),
    "in a relation with an inner join, a left join and an in over it": (
        _KEYS.replace(
            _JOIN_M, "    let i = rhs\n    inner join i on i.id == lhs.id\n" + _JOIN_M
        )
        + "query result:\n    from rhs\n    where rhs.key in keys\n    select b = id\n",
        (1, 1),
    ),
    "a let that captures the row of a left join": (
        f"query result:\n{_FIRST}    let near:\n        capture j\n        from rhs\n"
        "        where rhs.id == j.key\n        select id\n"
        f"    from lhs\n{_RHS.format('left')}{_JOIN_M}    let n = near\n"
        f"    inner join n on True\n{_READ}".replace(_ORDER, ""),
        (0, 1),
    ),
    # One relation holds all of the LEFT JOINs, or the LATERAL table before them.
    "several lefts, then a condition on them": (
        f"query result:\n{_FIRST}    from lhs\n{_joins(3)}{_JOIN_M}{_TESTED}{_READ}",
        (0, 1),
    ),
    "several lefts after it, then a condition on them": (
        f"query result:\n{_FIRST}    from lhs\n{_JOIN_M}{_joins(3)}{_TESTED}{_READ}",
        (1, 0),
    ),
}


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("shape", _APART)
def test_mysql_keeps_a_lateral_table_apart_from_the_joins_beside_it(
    tmp_path: Path, target: str, shape: str
) -> None:
    """MySQL 8.4.12 joins the rows of a LATERAL table that it fills again to the wrong rows
    where a hash JOIN that feeds it goes to disk: the other JOINs of such a SELECT, a
    required `any` or `in` among them, stand in a relation that MySQL does not merge, and
    outer JOINs, which it runs right, stay."""
    body, kept = _APART[shape]
    item = probe.join_witness(target, body)
    _, raw = probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    document = json.loads(raw)
    assert document["status"] == "VERIFIED", document["blockers"]
    ends = (
        document["sql"].count(" HAVING TRUE)"),
        document["sql"].count(" LIMIT 18446744073709551615)"),
    )
    assert ends == (kept if target == "mysql" else (0, 0))
    assert emission_public.decode_public(raw) == document


def test_mysql_refuses_a_value_that_each_table_doubles_over_an_outer_join(
    tmp_path: Path,
) -> None:
    """A column of a LEFT JOIN that each of 40 tables reads twice stays one column of it to
    the rule above, and the statement is refused for its size."""
    body = (
        f"table t0:\n    from lhs\n{_RHS.format('left')}"
        "    select:\n        id = lhs.id\n        x = j.key\n"
        + "".join(
            f"table t{n}:\n    from t{n - 1}\n    select:\n        id\n        x = x + x\n"
            for n in range(1, 40)
        )
        + "query result:\n    from t39\n    where x > 3\n    select b = id\n"
    )
    item = probe.join_witness("mysql", body)
    _, raw = probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    (blocker,) = json.loads(raw)["blockers"]
    assert blocker["subject"]["detail"] == "merged_expression_limit_exceeded"


@pytest.mark.parametrize("reads", (61, 62))
def test_mysql_copies_a_relation_apart_from_a_lateral_table_for_61_reads(
    tmp_path: Path, reads: int
) -> None:
    """MySQL would compute the relation for each read that it merges, so each read has a copy
    of its SQL. From the 62nd on, where a JOIN can hold no copy more, each read selects all
    rows of its name."""
    names = [f"t{n}" for n in range(reads)]
    body = (
        _TESTING
        + "".join(
            f"table {name}:\n    from filled\n    let j = rhs\n"
            "    inner join j on j.id == filled.id\n    select v = filled.v\n"
            for name in names
        )
        + f"table every:\n    union all {', '.join(names)}\n"
        "query result:\n    from every\n    select b = v\n"
    )
    item = probe.join_witness("mysql", body)
    _, raw = probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    document = json.loads(raw)
    assert document["status"] == "VERIFIED", document["blockers"]
    roles = [item["role"] for item in document["ranges"]]
    forms = [roles.count(role) for role in ("copy_open", "shared_open")]
    assert forms == ([61, 0] if reads == 61 else [0, 62])
    assert emission_public.decode_public(raw) == document


def test_a_mysql_relation_with_a_parameter_beside_a_lateral_table_is_read_by_name(
    tmp_path: Path,
) -> None:
    """A copy of such a relation's SQL would repeat its parameter."""
    filled = _TESTING.replace("v = m1.id", "v = m1.id + 7")
    twice = (
        f"{filled}query result:\n    from filled\n    let f = filled\n"
        "    inner join f on f.id == filled.id\n    select b = f.v\n"
    )
    forms = []
    for policy in ("preserve_literals", "bind_safe_literals"):
        item = probe.join_witness("mysql", twice, policy=policy)
        directory = tmp_path / policy
        directory.mkdir()
        _, raw = probe.compile_case(
            directory, item["source"], item["contract"], item["policy"]
        )
        document = json.loads(raw)
        assert document["status"] == "VERIFIED", document["blockers"]
        roles = [item["role"] for item in document["ranges"]]
        forms.append([roles.count(role) for role in ("copy_open", "shared_open")])
        assert emission_public.decode_public(raw) == document
    assert forms == [[2, 0], [0, 2]]


def test_two_reads_of_a_mysql_relation_share_one_choice_among_tied_rows(
    tmp_path: Path,
) -> None:
    """MySQL stores a relation with a test of its row in the select list: both reads
    select all rows of its name, where two copies could pick other tied rows."""
    body = (
        f"{_FILLED}table few:\n    from filled\n    where filled.id <= 1\n    select v\n"
        "table marked:\n    from filled\n    select:\n        id\n        known = v in few\n"
        "query result:\n    from marked\n    let m = marked\n"
        "    inner join m on m.id == marked.id\n    select b = marked.id\n"
    )
    item = probe.join_witness("mysql", body)
    _, raw = probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    document = json.loads(raw)
    assert document["status"] == "VERIFIED", document["blockers"]
    # `filled`, which `marked` and `few` read, and both reads of `marked`.
    names = re.findall(r"\(SELECT \* FROM (`p\d+`) LIMIT ", document["sql"])
    assert [names.count(name) for name in dict.fromkeys(names)] == [1, 2]


@pytest.mark.parametrize(
    ("shape", "role", "text"),
    [
        (TOP_K_SHAPES["cross"], "lateral_row_", ROW_TEST),
        (_APART["inner"][0], "kept_apart", " HAVING TRUE"),
    ],
    ids=["row test", "having"],
)
def test_the_replay_refuses_a_mysql_lateral_join_without_its_token(
    tmp_path: Path, shape: str, role: str, text: str
) -> None:
    item = probe.join_witness("mysql", shape, policy="bind_safe_literals")
    _, raw = probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    document = json.loads(raw)
    tokens = [r for r in document["ranges"] if r["role"].startswith(role)]
    start, end = tokens[0]["start"], tokens[-1]["end"]
    sql = document["sql"].encode()
    assert sql[start:end].decode() == text
    document["sql"] = (sql[:start] + sql[end:]).decode()
    document["ranges"] = [
        {**r, **{k: r[k] - (end - start) for k in ("start", "end") if r[k] >= end}}
        for r in document["ranges"]
        if r not in tokens
    ]
    with pytest.raises(ValueError):
        emission_public.decode_public(probe.encoded(document))


# Phase70 S11 x S12/S13: a let joined LATERAL reads the entry query's header
# like any other let of it, also when it ends in ORDER BY and LIMIT (a top-k
# per left row) and in the ON of a LEFT join. Each read renders where it is
# written, in rendering order with the bind-safe slots: PostgreSQL reuses one
# `$n` per parameter, MySQL writes one `?` per read.
# (owner kind, owner ordinal, PostgreSQL index, MySQL index) per occurrence.


# Phase70 S16: the body that joins a capturing let LEFT LATERAL groups by the
# let's null-extended column: every left row without a later row joins the one
# NULL group, and the let stays that JOIN's derived relation, never a CTE.
GROUPED_LEFT = """query result:
    let later:
        capture lhs
        from rhs
        where rhs.id > lhs.id
        select:
            later_id = id
    from lhs
    let l = later
    left join l on True
    group by:
        l.later_id
    select:
        later_id = l.later_id
        n = count()
"""
GROUPED_LEFT_SQL = {
    "postgres": (
        'WITH "p0" ("c0", "c1", "c2") AS (SELECT "m0"."order.id" AS "c0", '
        '"m0"."key value" AS "c1", "m1"."c0" AS "c2" FROM "public"."phase66 lhs é" '
        'AS "m0" LEFT JOIN LATERAL (SELECT "t1"."c0" AS "c0" FROM (SELECT '
        '"s0"."order.id" AS "c0", "s0"."key value" AS "c1" FROM '
        '"public"."phase66 rhs é" AS "s0" WHERE ("s0"."order.id" > '
        '"m0"."order.id")) AS "t1") AS "m1" ON CAST(TRUE AS pg_catalog.bool)), '
        '"p1" ("c0", "c1") AS (SELECT "t0"."c2" AS "c0", COUNT(*) AS "c1" FROM '
        '"p0" AS "t0" GROUP BY "t0"."c2") SELECT "t3"."c0" AS "later_id", '
        '"t3"."c1" AS "n" FROM "p1" AS "t3"'
    ),
    "mysql": (
        "WITH `p0` (`c0`, `c1`, `c2`) AS (SELECT `m0`.`order.id` AS `c0`, "
        "`m0`.`key value` AS `c1`, `m1`.`c0` AS `c2` FROM `phase66`.`phase66 lhs é` "
        "AS `m0` LEFT JOIN LATERAL (SELECT `t1`.`c0` AS `c0` FROM (SELECT "
        "`s0`.`order.id` AS `c0`, `s0`.`key value` AS `c1` FROM "
        "`phase66`.`phase66 rhs é` AS `s0` WHERE (`s0`.`order.id` > "
        "`m0`.`order.id`)) AS `t1`) AS `m1` ON CAST(TRUE AS SIGNED)), "
        "`p1` (`c0`, `c1`) AS (SELECT `t0`.`c2` AS `c0`, COUNT(*) AS `c1` FROM "
        "`p0` AS `t0` GROUP BY `t0`.`c2`) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t3`.`c0` AS `later_id`, "
        "`t3`.`c1` AS `n` FROM `p1` AS `t3`"
    ),
}


@pytest.mark.parametrize("target", TARGETS)
def test_the_outer_body_groups_by_a_null_extended_lateral_column(
    tmp_path: Path, target: str
) -> None:
    item = probe.join_witness(target, GROUPED_LEFT)
    _, outcome = probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    raw = outcome
    document = json.loads(raw)
    assert document["status"] == "VERIFIED", document
    assert document["sql"] == GROUPED_LEFT_SQL[target]
    assert [(c["label"], c["nullable"]) for c in document["columns"]] == [
        ("later_id", True),
        ("n", False),
    ]
    assert emission_public.decode_public(raw) == document
    with pytest.raises(ValueError):
        emission_public.decode_public(raw.replace(b"LATERAL (", b"NOTLATER", 1))


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("rule", ("R19", "R21"))
def test_lateral_top_k_order_and_limit_evidence_is_exact(
    tmp_path: Path, target: str, rule: str
) -> None:
    _, outcome = _top_k(tmp_path, target, "left")
    raw = outcome
    document = json.loads(raw)
    assert emission_public.decode_public(raw) == document
    checks = [
        requirement
        for requirement in document["requirements"]
        if requirement["denominator"] == "generated" and requirement["rule"] == rule
    ]
    assert checks and all(requirement["evidence"] == [] for requirement in checks)
    checks[0]["evidence"] = [["unmapped_proposition"]]
    with pytest.raises(ValueError):
        emission_public.decode_public(probe.encoded(document))


# Forged-input tests: ported to Rust by the forge-port lanes (owner 2026-12-07), kept until then.


# Phase70 S13: a LEFT JOIN reads the let LATERAL and keeps every left row: a
# left row without a pair gets one row whose let fields are NULL, its ON only
# chooses pairs, and every later reader sees the let's fields null-extended.

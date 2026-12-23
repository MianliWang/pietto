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
        "AS SIGNED)) AND (`s4`.`c1` <> CAST(? AS SIGNED)))) SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `t7`.`c0` "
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


def test_the_replay_refuses_a_mysql_join_without_its_row_test(tmp_path: Path) -> None:
    _, raw = _top_k(tmp_path, "mysql", "cross")
    document = json.loads(raw)
    tokens = [r for r in document["ranges"] if r["role"].startswith("lateral_row_")]
    start, end = tokens[0]["start"], tokens[-1]["end"]
    sql = document["sql"].encode()
    assert sql[start:end].decode() == ROW_TEST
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

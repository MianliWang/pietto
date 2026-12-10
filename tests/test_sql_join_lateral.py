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
import dataclasses
from pietto._project import project_sql_emission_rows as rows
from pietto._project.project_sql_emission_ast import SQLJoinQuery, inline_body
from pietto._project.project_sql_emission_joins import JoinBody
from pietto._project.project_sql_emission_results import RowResultBody
from pietto._project.project_sql_emission_verification import (
    verify_project_sql_emission,
    verify_row_bytes,
    verify_row_query,
)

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
        "AS SIGNED)) AND (`s4`.`c1` <> CAST(? AS SIGNED)))) SELECT `t7`.`c0` "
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
        "`p0` AS `t0` GROUP BY `t0`.`c2`) SELECT `t3`.`c0` AS `later_id`, "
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
    assert probe.decode_public(raw) == document
    with pytest.raises(ValueError):
        probe.decode_public(raw.replace(b"LATERAL (", b"NOTLATER", 1))


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("rule", ("R19", "R21"))
def test_lateral_top_k_order_and_limit_evidence_is_exact(
    tmp_path: Path, target: str, rule: str
) -> None:
    _, outcome = _top_k(tmp_path, target, "left")
    raw = outcome
    document = json.loads(raw)
    assert probe.decode_public(raw) == document
    checks = [
        requirement
        for requirement in document["requirements"]
        if requirement["denominator"] == "generated" and requirement["rule"] == rule
    ]
    assert checks and all(requirement["evidence"] == [] for requirement in checks)
    checks[0]["evidence"] = [["unmapped_proposition"]]
    with pytest.raises(ValueError):
        probe.decode_public(probe.encoded(document))


# Forged-input tests: ported to Rust by the forge-port lanes (owner 2026-12-07), kept until then.


SHAPES = {
    "cross": LET
    + "    let m1 = m\n    cross join m1\n"
    + "    select:\n        a = lhs.id\n        b = m1.v\n",
    "inner": LET
    + "    let m1 = m\n    inner join m1 on True\n"
    + "    select:\n        a = lhs.id\n        b = m1.v\n",
    # The lateral JOIN reads the row of a LEFT JOIN (r is null-extended) and
    # is followed by another JOIN and a WHERE; its literals render between
    # the left relation and its ON.
    "chain": """query result:
    let m:
        capture lhs
        capture r
        from rhs
        where rhs.key == lhs.key and rhs.id > 5 and rhs.id != r.id
        select:
            id
            w = r.key
    from lhs
    let r = rhs
    left join r on lhs.id == r.id
    let m1 = m
    inner join m1 on m1.id > 7
    let z = rhs
    cross join z
    where m1.id > 9
    select:
        a = lhs.id
        b = m1.w
        c = z.id
""",
}


def _lateral(tmp_path: Path, target: str, shape: str, policy="bind_safe_literals"):
    item = probe.join_witness(target, SHAPES[shape], policy=policy)
    return probe.build_case(tmp_path, item["source"], item["contract"], item["policy"])


def _nodes(query, kind):
    """Every realized node of one class, inline let bodies included."""
    found, pending, seen = [], list(query.units), set()
    while pending:
        value = pending.pop()
        if id(value) in seen:
            continue
        seen.add(id(value))
        if type(value) is kind:
            found.append(value)
        if type(value) is tuple:
            pending.extend(value)
        elif type(value).__module__.startswith("pietto._project.project_sql_emission"):
            if dataclasses.is_dataclass(value):
                pending.extend(
                    getattr(value, f.name) for f in dataclasses.fields(value)
                )
    return found


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    "mutation",
    (
        "right_alias",
        "other_left_column",
        "nullable_drift",
        "truncated_let",
        "named_producer",
    ),
)
def test_a_forged_lateral_input_fails_the_independent_verifier(
    tmp_path: Path, target: str, mutation: str
) -> None:
    _, outcome = _lateral(tmp_path, target, "chain", "preserve_literals")
    artifact = outcome.artifact
    assert artifact is not None
    query = artifact.ast
    assert type(query) is SQLJoinQuery
    (unit,) = [
        u
        for u in query.units
        if type(u) is JoinBody and inline_body(u.inputs[1].producer)
    ]
    left, right = unit.inputs
    first, second, third = sorted(
        _nodes(query, rows.SQLCapturedReference),
        key=lambda value: value.original.ref.position,
    )
    # lhs.key and r.id in the let's WHERE, then r.key in its SELECT.
    assert [first.column.name, second.column.name, third.column.name] == [
        "c1",
        "c2",
        "c3",
    ]
    assert {first.scope, second.scope, third.scope} == {left.symbol}
    if mutation == "right_alias":
        # A valid alias of the same JOIN: its own right input.
        changes = [(second, "scope", right.symbol)]
    elif mutation == "other_left_column":
        changes = [(second, "column", third.column)]
    elif mutation == "nullable_drift":
        changes = [
            (
                second,
                "realization",
                dataclasses.replace(second.realization, nullable=False),
            )
        ]
    elif mutation == "truncated_let":
        changes = [(right, "producer", right.producer.scan.body)]
    else:
        # The capture-free left producer of the same statement.
        changes = [(right, "producer", left.producer)]
    originals = [(node, name, getattr(node, name)) for node, name, _ in changes]
    try:
        for node, name, value in changes:
            object.__setattr__(node, name, value)
        assert not verify_row_query(artifact.request, query)
    finally:
        for node, name, value in originals:
            object.__setattr__(node, name, value)
    assert verify_row_query(artifact.request, query)


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("mutation", ("dropped_lateral", "correlation_to_right"))
def test_forged_lateral_bytes_fail_the_byte_verifier(
    tmp_path: Path, target: str, mutation: str
) -> None:
    _, outcome = _lateral(tmp_path, target, "cross", "preserve_literals")
    artifact = outcome.artifact
    assert artifact is not None
    q = '"' if target == "postgres" else "`"
    sql = artifact.rendered.sql.decode()
    if mutation == "dropped_lateral":
        corrupted = sql.replace("CROSS JOIN LATERAL (", "CROSS JOIN (")
    else:
        corrupted = sql.replace(
            f"= {q}m0{q}.{q}key value{q})", f"= {q}m1{q}.{q}key value{q})"
        )
    assert corrupted != sql
    changed = dataclasses.replace(artifact.rendered, sql=corrupted.encode("utf-8"))
    assert not verify_row_bytes(artifact.ast, changed)
    assert not verify_project_sql_emission(
        dataclasses.replace(artifact, rendered=changed), artifact.request
    ).verified


# Phase70 S13: a LEFT JOIN reads the let LATERAL and keeps every left row: a
# left row without a pair gets one row whose let fields are NULL, its ON only
# chooses pairs, and every later reader sees the let's fields null-extended.
LEFT_SHAPES = {
    "left": LET
    + "    let m1 = m\n    left join m1 on m1.id > 3\n"
    + "    select:\n        a = lhs.id\n        b = m1.v\n        c = m1.id\n",
    # A later EXISTS let captures the null-extended m1 and a WHERE tests it.
    "downstream": LET.replace(
        "    from lhs\n",
        "    let e:\n        capture m1\n        from rhs\n"
        "        where rhs.id == m1.id\n        select:\n            id\n"
        "    from lhs\n",
    )
    + "    let m1 = m\n    left join m1 on True\n"
    + "    where exists e or m1.id is None\n"
    + "    select:\n        a = lhs.id\n        c = m1.id\n",
}


def _left(tmp_path: Path, target: str, shape: str):
    item = probe.join_witness(target, LEFT_SHAPES[shape], policy="bind_safe_literals")
    return probe.build_case(tmp_path, item["source"], item["contract"], item["policy"])


@pytest.mark.parametrize("target", TARGETS)
def test_a_forged_left_lateral_output_fails_the_independent_verifier(
    tmp_path: Path, target: str
) -> None:
    _, outcome = _left(tmp_path, target, "left")
    artifact = outcome.artifact
    assert artifact is not None
    query = artifact.ast
    assert type(query) is SQLJoinQuery
    (unit,) = [u for u in query.units if type(u) is JoinBody]
    column = unit.columns[2]
    assert column.column.realization.nullable is True
    original = column.column
    # The let's NOT NULL id claimed non-null after the LEFT JOIN.
    object.__setattr__(
        column,
        "column",
        dataclasses.replace(
            original,
            realization=dataclasses.replace(original.realization, nullable=False),
        ),
    )
    try:
        assert not verify_row_query(artifact.request, query)
    finally:
        object.__setattr__(column, "column", original)
    assert verify_row_query(artifact.request, query)


def _top_k_forge(tmp_path: Path, target: str, kind: str, policy="bind_safe_literals"):
    item = probe.join_witness(target, TOP_K_SHAPES[kind], policy=policy)
    return probe.build_case(tmp_path, item["source"], item["contract"], item["policy"])


def _top_k_result(query):
    (unit,) = [
        u
        for u in query.units
        if type(u) is JoinBody and inline_body(u.inputs[1].producer)
    ]
    result = unit.inputs[1].producer
    assert type(result) is RowResultBody
    return unit, result


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    "mutation",
    ("limit_value", "order_direction", "named_result", "dropped_result"),
)
def test_a_forged_lateral_top_k_fails_the_independent_verifier(
    tmp_path: Path, target: str, mutation: str
) -> None:
    _, outcome = _top_k_forge(tmp_path, target, "left")
    artifact = outcome.artifact
    assert artifact is not None
    query = artifact.ast
    assert type(query) is SQLJoinQuery
    unit, result = _top_k_result(query)
    right = unit.inputs[1]
    assert result.limit is not None and result.order is not None
    first = result.order.items[0]
    if mutation == "limit_value":
        changes = [(result.limit, "value", 3)]
    elif mutation == "order_direction":
        changes = [(first, "direction", "ASC")]
    elif mutation == "named_result":
        # The name an ordinary result body of the same position would take.
        changes = [(result, "symbol", query.units[0].symbol)]
    else:
        # ORDER BY and LIMIT dropped: the JOIN reads the let's projection.
        changes = [(right, "producer", result.scan.body)]
    originals = [(node, name, getattr(node, name)) for node, name, _ in changes]
    try:
        for node, name, value in changes:
            object.__setattr__(node, name, value)
        assert not verify_row_query(artifact.request, query)
    finally:
        for node, name, value in originals:
            object.__setattr__(node, name, value)
    assert verify_row_query(artifact.request, query)


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("mutation", ("dropped_limit", "flipped_direction"))
def test_forged_lateral_top_k_bytes_fail_the_byte_verifier(
    tmp_path: Path, target: str, mutation: str
) -> None:
    _, outcome = _top_k_forge(tmp_path, target, "cross")
    artifact = outcome.artifact
    assert artifact is not None
    sql = artifact.rendered.sql.decode()
    corrupted = (
        sql.replace(" LIMIT 2) AS ", ") AS ")
        if mutation == "dropped_limit"
        else sql.replace(" DESC, ", " ASC, ")
    )
    assert corrupted != sql
    changed = dataclasses.replace(artifact.rendered, sql=corrupted.encode("utf-8"))
    assert not verify_row_bytes(artifact.ast, changed)
    assert not verify_project_sql_emission(
        dataclasses.replace(artifact, rendered=changed), artifact.request
    ).verified

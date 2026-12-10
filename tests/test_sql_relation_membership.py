"""Closed `[not] in` relation reads: three-valued membership in one whole block.

`v in r` compares `v` with the one output column of the relation `r` through
an expression block use of its owner, never one of the owner's FROM, JOIN or
set inputs. It keeps the three-valued logic of the literal-list `in` (NULL for
a NULL left value over a non-empty relation and for a NULL candidate without a
match), is never folded into literal options, SEMI/ANTI JOIN or COALESCE, and
reads `r` as a top-level CTE or a qualified source, so the LIMIT of a closed
relation stays inside its own CTE and no `IN (... LIMIT ...)` shape exists.
"""

from __future__ import annotations

import json
from pathlib import Path

import pytest

import _pietto_sql_emission as probe
import _pietto_sql_emission_portable as portable
import _pietto_sql_emission_pure_boundary as pure
import _pietto_sql_float_cells as float_cells
from pietto._project import project_sql_emission_rows as rows
from pietto._project.project_sql_emission import serialize_project_sql_emission
from pietto._project.project_sql_emission_ast import RowValueColumn
from pietto._project.project_sql_emission_verification import (
    verify_project_sql_emission,
)
from pietto._project.project_sql_plan import ProjectSQLPlan

TARGETS = ("postgres", "mysql")
LIMITED = """query result:
    let picked:
        from rhs
        select:
            id
        order by:
            id
        limit 2
    from lhs
    where key not in picked
    select:
        a = lhs.id
        f = id in keys
query keys:
    from rhs
    select:
        key
"""


def _emit(tmp_path: Path, target: str, body: str, *, contract=None, policy=None):
    item = probe.join_witness(target, body, policy=policy or "preserve_literals")
    return probe.build_case(
        tmp_path, item["source"], contract or item["contract"], item["policy"]
    )


def _observed(artifact) -> None:
    observed = portable.export_emission_observation(artifact, artifact.request)
    assert observed.status is portable.ObservationStatus.OK
    assert observed.canonical_bytes is not None
    decoded = pure.parse_emission_observation(observed.canonical_bytes)
    assert decoded.status is pure.Status.OK, decoded
    assert portable.verify_emission_observation(
        observed.canonical_bytes, artifact, artifact.request
    ).corresponds


def _block_reads(artifact):
    query = artifact.ast
    values = [
        *(
            column.value
            for body in query.bodies
            for column in body.columns
            if type(column) is RowValueColumn
        ),
        *(
            body.predicate.value
            for body in query.bodies
            if getattr(body, "predicate", None) is not None
        ),
    ]
    return [
        node
        for value in values
        for node in rows.value_nodes(value)
        if type(node) is rows.SQLBlockRead
    ]


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    "mutation", ("kind", "operand", "target", "realization", "rendered_sql")
)
def test_membership_emission_tampering_is_refused(
    tmp_path: Path, target: str, mutation: str
) -> None:
    _, outcome = _emit(tmp_path, target, LIMITED)
    artifact = outcome.artifact
    assert artifact is not None
    request = artifact.request
    assert verify_project_sql_emission(artifact, request).verified
    first, second = sorted(_block_reads(artifact), key=lambda r: r.kind)
    if mutation == "rendered_sql":
        sql = artifact.rendered.sql
        changed = sql.replace(b" NOT IN (", b" IN (", 1)
        assert changed != sql
        object.__setattr__(artifact.rendered, "sql", changed)
        try:
            assert not verify_project_sql_emission(artifact, request).verified
        finally:
            object.__setattr__(artifact.rendered, "sql", sql)
        return
    field, value = {
        # Each forged value is itself well formed: the other read's kind,
        # operand or target, or the existence carrier.
        "kind": ("kind", second.kind),
        "operand": ("operands", second.operands),
        "target": ("target", second.target),
        "realization": ("realization", rows._bool(target, False)),
    }[mutation]
    original = getattr(first, field)
    object.__setattr__(first, field, value)
    try:
        assert not verify_project_sql_emission(artifact, request).verified
    finally:
        object.__setattr__(first, field, original)
    assert verify_project_sql_emission(artifact, request).verified


# Phase70 S14: `v [NOT] IN m` of a let with capture lines renders that let
# inline at the read, `(v [NOT] IN (SELECT e<n>.c0 FROM (<let bodies>) AS
# e<n>))`; its correlated references name the reading body's alias, its left
# value renders first and keeps the literal-list three-valued logic.
CORRELATED = {
    "select": """query result:
    let matched:
        capture lhs
        from rhs
        where rhs.key == lhs.key and rhs.id > 0
        select:
            id
    from lhs
    where lhs.id > 1
    select:
        a = lhs.id
        f = lhs.id in matched
""",
    # A correlated scalar read is the left value of a correlated NOT IN.
    "where": """query result:
    let same:
        capture lhs
        from rhs
        where rhs.key == lhs.key and rhs.id > 1
        select:
            id
    let other:
        capture lhs
        from rhs
        where rhs.id == lhs.id and rhs.id > 2
        select:
            id
    from lhs
    where scalar other.id not in same and lhs.id > 3
    select:
        a = lhs.id
""",
}
CORRELATED_SQL = {
    ("select", "postgres"): (
        'WITH "p0" ("c0", "c1") AS (SELECT "s1"."order.id" AS "c0", '
        '"s1"."key value" AS "c1" FROM "public"."phase66 lhs é" AS "s1" '
        'WHERE ("s1"."order.id" > CAST($1 AS pg_catalog.int8))) '
        'SELECT "t3"."c0" AS "a", ("t3"."c0" IN (SELECT "e0"."c0" FROM '
        '(SELECT "t1"."c0" AS "c0" FROM (SELECT "s0"."order.id" AS "c0", '
        '"s0"."key value" AS "c1" FROM "public"."phase66 rhs é" AS "s0" '
        'WHERE (("s0"."key value" = "t3"."c1") AND '
        '("s0"."order.id" > CAST($2 AS pg_catalog.int8)))) AS "t1") AS "e0")) '
        'AS "f" FROM "p0" AS "t3"'
    ),
    ("select", "mysql"): (
        "WITH `p0` (`c0`, `c1`) AS (SELECT `s1`.`order.id` AS `c0`, "
        "`s1`.`key value` AS `c1` FROM `phase66`.`phase66 lhs é` AS `s1` "
        "WHERE (`s1`.`order.id` > CAST(? AS SIGNED))) "
        "SELECT `t3`.`c0` AS `a`, (`t3`.`c0` IN (SELECT `e0`.`c0` FROM "
        "(SELECT `t1`.`c0` AS `c0` FROM (SELECT `s0`.`order.id` AS `c0`, "
        "`s0`.`key value` AS `c1` FROM `phase66`.`phase66 rhs é` AS `s0` "
        "WHERE ((`s0`.`key value` = `t3`.`c1`) AND "
        "(`s0`.`order.id` > CAST(? AS SIGNED)))) AS `t1`) AS `e0`)) "
        "AS `f` FROM `p0` AS `t3`"
    ),
    ("where", "postgres"): (
        'WITH "p0" ("c0", "c1") AS (SELECT "s2"."order.id" AS "c0", '
        '"s2"."key value" AS "c1" FROM "public"."phase66 lhs é" AS "s2" '
        'WHERE (((SELECT "e1"."c0" FROM (SELECT "t3"."c0" AS "c0" FROM '
        '(SELECT "s1"."order.id" AS "c0", "s1"."key value" AS "c1" '
        'FROM "public"."phase66 rhs é" AS "s1" '
        'WHERE (("s1"."order.id" = "s2"."order.id") AND '
        '("s1"."order.id" > CAST($1 AS pg_catalog.int8)))) AS "t3") AS "e1") '
        'NOT IN (SELECT "e0"."c0" FROM (SELECT "t1"."c0" AS "c0" FROM '
        '(SELECT "s0"."order.id" AS "c0", "s0"."key value" AS "c1" '
        'FROM "public"."phase66 rhs é" AS "s0" '
        'WHERE (("s0"."key value" = "s2"."key value") AND '
        '("s0"."order.id" > CAST($2 AS pg_catalog.int8)))) AS "t1") AS "e0")) '
        'AND ("s2"."order.id" > CAST($3 AS pg_catalog.int8)))) '
        'SELECT "t5"."c0" AS "a" FROM "p0" AS "t5"'
    ),
    ("where", "mysql"): (
        "WITH `p0` (`c0`, `c1`) AS (SELECT `s2`.`order.id` AS `c0`, "
        "`s2`.`key value` AS `c1` FROM `phase66`.`phase66 lhs é` AS `s2` "
        "WHERE (((SELECT `e1`.`c0` FROM (SELECT `t3`.`c0` AS `c0` FROM "
        "(SELECT `s1`.`order.id` AS `c0`, `s1`.`key value` AS `c1` "
        "FROM `phase66`.`phase66 rhs é` AS `s1` "
        "WHERE ((`s1`.`order.id` = `s2`.`order.id`) AND "
        "(`s1`.`order.id` > CAST(? AS SIGNED)))) AS `t3`) AS `e1`) "
        "NOT IN (SELECT `e0`.`c0` FROM (SELECT `t1`.`c0` AS `c0` FROM "
        "(SELECT `s0`.`order.id` AS `c0`, `s0`.`key value` AS `c1` "
        "FROM `phase66`.`phase66 rhs é` AS `s0` "
        "WHERE ((`s0`.`key value` = `s2`.`key value`) AND "
        "(`s0`.`order.id` > CAST(? AS SIGNED)))) AS `t1`) AS `e0`)) "
        "AND (`s2`.`order.id` > CAST(? AS SIGNED)))) "
        "SELECT `t5`.`c0` AS `a` FROM `p0` AS `t5`"
    ),
}
# The literals of each shape in rendering order (outer before inner in SELECT;
# the left value's let before the read let before the later conjunct in WHERE).
CORRELATED_LITERALS = {"select": ("1", "0"), "where": ("2", "1", "3")}


def _preserved(sql: str, literals) -> str:
    for index, literal in enumerate(literals, start=1):
        sql = sql.replace(f"${index} ", f"{literal} ", 1)
        sql = sql.replace("CAST(? AS", f"CAST({literal} AS", 1)
    return sql


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("shape", sorted(CORRELATED))
@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
def test_a_correlated_membership_renders_its_let_inline_after_its_value(
    tmp_path: Path, target: str, shape: str, policy: str
) -> None:
    from pietto._project import project_sql_plan_portable as transport

    checked, outcome = _emit(tmp_path, target, CORRELATED[shape], policy=policy)
    document = json.loads(serialize_project_sql_emission(outcome))
    assert document["status"] == "VERIFIED", document
    expected = CORRELATED_SQL[shape, target]
    literals = CORRELATED_LITERALS[shape]
    if policy == "preserve_literals":
        expected = _preserved(expected, literals)
    assert document["sql"] == expected
    assert " LIMIT " not in document["sql"]
    plan = checked.plan
    assert type(plan) is ProjectSQLPlan
    kinds = {type(plan.expressions[c.read.position]).__name__ for c in plan.captures}
    assert kinds == (
        {"ProjectSQLRelationMembership"}
        if shape == "select"
        else {"ProjectSQLRelationMembership", "ProjectSQLRelationScalar"}
    )
    # Every let is inline: no CTE but the reading body's own.
    quote = "`" if target == "mysql" else '"'
    assert f"{quote}p1{quote}" not in document["sql"]
    if shape == "select":
        assert [(c["label"], c["nullable"]) for c in document["columns"]] == [
            ("a", False),
            ("f", True),
        ]
    artifact = outcome.artifact
    assert artifact is not None
    kinds_rules = [(r.kind, r.rule) for r in artifact.generated_requirements]
    assert kinds_rules.count(("inline_stage_use", "R11")) == len(plan.captures)
    if policy == "bind_safe_literals":
        assert [(u.ordinal, u.server_index) for u in artifact.parameter_uses] == [
            (i, i + 1) for i in range(len(literals))
        ]
    _observed(artifact)
    with pytest.raises(transport.TransportError) as refused:
        transport.build_project_sql_plan_portable(checked)
    assert refused.value.issue is transport.RuntimeIssue.UNSUPPORTED_VALUE


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    "mutation", ("swapped_targets", "other_kind", "inner_producer", "rendered_sql")
)
def test_a_forged_correlated_membership_fails_the_verifiers(
    tmp_path: Path, target: str, mutation: str
) -> None:
    _, outcome = _emit(tmp_path, target, CORRELATED["where"])
    artifact = outcome.artifact
    assert artifact is not None
    request = artifact.request
    assert verify_project_sql_emission(artifact, request).verified
    membership, scalar = sorted(_block_reads(artifact), key=lambda r: r.kind)
    assert (membership.kind, scalar.kind) == ("not_in", "scalar")
    if mutation == "rendered_sql":
        # The let's alias of the other read: a valid alias of the statement.
        sql = artifact.rendered.sql
        q = b'"' if target == "postgres" else b"`"
        changed = sql.replace(
            b"NOT IN (SELECT " + q + b"e0", b"NOT IN (SELECT " + q + b"e1"
        )
        assert changed != sql
        object.__setattr__(artifact.rendered, "sql", changed)
        try:
            assert not verify_project_sql_emission(artifact, request).verified
        finally:
            object.__setattr__(artifact.rendered, "sql", sql)
        return
    # Valid-looking values: the other inline let's target (both read the same
    # row), the membership's other kind, the let's own inner stage body.
    changes = {
        "swapped_targets": [
            (membership, "target", scalar.target),
            (scalar, "target", membership.target),
        ],
        "other_kind": [(membership, "kind", "in")],
        "inner_producer": [
            (membership.target, "producer", membership.target.producer.scan.body)
        ],
    }[mutation]
    originals = [(node, name, getattr(node, name)) for node, name, _ in changes]
    try:
        for node, name, value in changes:
            object.__setattr__(node, name, value)
        assert not verify_project_sql_emission(artifact, request).verified
    finally:
        for node, name, value in originals:
            object.__setattr__(node, name, value)
    assert verify_project_sql_emission(artifact, request).verified


# Owner decision 2026-10-15 (D70.05): a correlated `[not] in` of a let ending in
# ORDER BY and LIMIT is PostgreSQL only. The let's result body stays inside the
# read's own derived table, so no IN subquery carries a LIMIT itself:
# `(v [NOT] IN (SELECT e<n>.c0 FROM (... ORDER BY ... LIMIT <n>) AS e<n>))`.
# MySQL emission refuses the read before any SQL exists.
ORDERED = {
    # ORDER BY a field the let does not select (a hidden column), then its own.
    "select": CORRELATED["select"].replace(
        "            id\n    from lhs",
        "            id\n        order by:\n            key desc\n            id\n"
        "        limit 2\n    from lhs",
    ),
    "where": """query result:
    let matched:
        capture lhs
        from rhs
        where rhs.key == lhs.key and rhs.id > 2
        select:
            id
        order by:
            id
        limit 2
    from lhs
    where lhs.id not in matched and lhs.id > 3
    select:
        a = lhs.id
""",
}


@pytest.mark.parametrize(
    "mutation", ("limit_value", "dropped_result", "negated", "rendered_limit")
)
def test_a_forged_ordered_membership_fails_the_verifiers(
    tmp_path: Path, mutation: str
) -> None:
    _, outcome = _emit(tmp_path, "postgres", ORDERED["where"])
    artifact = outcome.artifact
    assert artifact is not None
    request = artifact.request
    assert verify_project_sql_emission(artifact, request).verified
    (read,) = _block_reads(artifact)
    result = read.target.producer
    if mutation == "rendered_limit":
        sql = artifact.rendered.sql
        changed = sql.replace(b" LIMIT 2) AS ", b" LIMIT 3) AS ")
        assert changed != sql
        object.__setattr__(artifact.rendered, "sql", changed)
        try:
            assert not verify_project_sql_emission(artifact, request).verified
        finally:
            object.__setattr__(artifact.rendered, "sql", sql)
        return
    # Valid-looking values: another static limit, the let's own projection
    # (one-column reads of it stay well formed) and the other membership kind.
    assert result.limit is not None
    changes = {
        "limit_value": [(result.limit, "value", 3)],
        "dropped_result": [(read.target, "producer", result.scan.body)],
        "negated": [(read, "kind", "in")],
    }[mutation]
    originals = [(node, name, getattr(node, name)) for node, name, _ in changes]
    try:
        for node, name, value in changes:
            object.__setattr__(node, name, value)
        assert not verify_project_sql_emission(artifact, request).verified
    finally:
        for node, name, value in originals:
            object.__setattr__(node, name, value)
    assert verify_project_sql_emission(artifact, request).verified


# R01 (D77.28, PL.13): in the R01 cells (Freeze 3) MySQL 8.4.12 returned the
# outer rows of `-0.0` and `0.0` twice for r01_c_kw_in and r01_c_kw_nn_in
# under semijoin materialization, so MySQL refuses every Float read of a let
# with capture lines outside a SELECT item, at its own read. The uncorrelated
# forms, a SELECT item and a Text read of such a let emit as before.
R01_CLASS_C = tuple(name for name in float_cells.R01_FORMS if "_c_" in name)


def _emitted_as_main(directory: Path, name: str):
    """A MySQL artifact of the R01 form ``name`` and its emission document,
    made as main does (rows.AS_MAIN), which shuts the R01 refusal."""
    token = rows.AS_MAIN.set(True)
    try:
        outcome = float_cells.build(directory, "mysql", float_cells.R01_FORMS[name])
        artifact = outcome.artifact
        assert outcome.status == "VERIFIED" and artifact is not None
        observed = portable.export_emission_observation(artifact, artifact.request)
    finally:
        rows.AS_MAIN.reset(token)
    assert observed.canonical_bytes is not None
    return artifact, observed.canonical_bytes


@pytest.mark.parametrize("name", ("r01_c_kw_in", "r01_c_kn_not_in"))
def test_a_correlated_float_membership_refused_otherwise_reports_main(
    tmp_path: Path, monkeypatch, name: str
) -> None:
    """D77.37: a class C form that main refuses for another reason reports
    main's whole list, without the R01 blocker: under the unreviewed MySQL
    release 8.4.11 the release blocker, and refused by a check later than
    the emission blockers, that check's."""
    from pietto._project import project_sql_emission as emission

    body = float_cells.R01_FORMS[name]
    release = float_cells.build(tmp_path / "release", "mysql", body, "8.4.11")
    assert [(b.code, b.detail) for b in release.blockers] == [
        ("PIE-B1003", "target_release_not_reviewed")
    ]
    monkeypatch.setattr(emission, "verify_row_query", lambda request, query: False)
    late = float_cells.build(tmp_path / "late", "mysql", body)
    assert [(b.code, b.detail) for b in late.blockers] == [
        ("PIE-B1008", "plan_ast_correspondence")
    ]


@pytest.mark.parametrize("name", R01_CLASS_C)
def test_a_forged_correlated_float_membership_fails_the_verifiers(
    tmp_path: Path, monkeypatch, name: str
) -> None:
    """Emitted as main, past emission's refusal, a class C artifact is
    refused by the live verifier from its plan, also with the emission
    blockers it derives again made to see no such read, and by the pure
    boundary from its document, each by its own reading."""
    artifact, document = _emitted_as_main(tmp_path, name)
    for _ in range(2):
        assert verify_project_sql_emission(artifact, artifact.request).issues == (
            "plan_ast_correspondence",
        )
        monkeypatch.setattr(rows, "mysql_float_memberships", lambda plan: ())
    refused = pure.parse_emission_observation(document)
    assert (refused.status, refused.detail) == (
        pure.Status.INVALID_RELATION,
        "MySQL Float block membership",
    )

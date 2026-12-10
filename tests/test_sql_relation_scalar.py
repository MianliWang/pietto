"""Closed scalar reads: ``scalar r.c`` reads one output column of one whole block.

A scalar read is an expression block use of its owner, never one of its FROM,
JOIN or set inputs. It is emitted as ``(SELECT e.c FROM p AS e)`` over the read
block's top-level CTE (or its qualified source), reads NULL when that block has
no row, and leaves more than one row to the database's own runtime error; no
LIMIT is added.
"""

from __future__ import annotations

import json
from pathlib import Path

import pytest

import _pietto_sql_emission as probe
import _pietto_sql_emission_portable as portable
import _pietto_sql_emission_pure_boundary as pure
from pietto._project import project_sql_emission_rows as rows
from pietto._project.project_sql_emission import serialize_project_sql_emission
from pietto._project.project_sql_emission_ast import SQLRowQuery
from pietto._project.project_sql_plan import ProjectSQLPlan
from pietto._project import project_sql_plan_expressions as row

TARGETS = ("postgres", "mysql")
CANONICAL = """query result:
    let picked:
        from rhs
        where id > 0
        select:
            rid = id
    let counted:
        from rhs
        select:
            n = count()
    from lhs
    where id == scalar picked.rid
    select:
        a = lhs.id
        n = scalar counted.n
        k = scalar rhs.key
"""


def _emit(tmp_path: Path, target: str, body: str, *, contract=None):
    item = probe.join_witness(target, body)
    return probe.build_case(
        tmp_path, item["source"], contract or item["contract"], item["policy"]
    )


def _observed(outcome) -> None:
    artifact = outcome.artifact
    observed = portable.export_emission_observation(artifact, artifact.request)
    assert observed.status is portable.ObservationStatus.OK
    assert observed.canonical_bytes is not None
    assert (
        pure.parse_emission_observation(observed.canonical_bytes).status
        is pure.Status.OK
    )
    assert portable.verify_emission_observation(
        observed.canonical_bytes, artifact, artifact.request
    ).corresponds


@pytest.mark.parametrize("target", TARGETS)
def test_a_tampered_scalar_read_is_refused_by_the_emission_verifier(
    tmp_path: Path, target: str
) -> None:
    from dataclasses import replace

    from pietto._project.project_sql_emission_verification import verify_row_query

    _, outcome = _emit(tmp_path, target, CANONICAL)
    artifact = outcome.artifact
    assert artifact is not None
    query = artifact.ast
    assert type(query) is SQLRowQuery and verify_row_query(artifact.request, query)
    final = query.bodies[-1]
    (other, _), (read, index) = (
        (column.value, i)
        for i, column in enumerate(final.columns)
        if type(column.value) is rows.SQLBlockRead
    )
    assert (read.target.source is not None, read.column) == (True, 1)
    for forged in (
        # The source's other existing column, the other read's block, an
        # existence kind, and a NOT NULL realization of the same carrier.
        replace(read, column=0),
        replace(read, target=other.target),
        replace(read, kind="exists"),
        replace(read, realization=replace(read.realization, nullable=False)),
    ):
        columns = list(final.columns)
        columns[index] = replace(columns[index], value=forged)
        bodies = (*query.bodies[:-1], replace(final, columns=tuple(columns)))
        assert not verify_row_query(artifact.request, replace(query, bodies=bodies))


# Phase70 S14: a scalar read of a let with capture lines renders that let
# inline at the read, `(SELECT e<n>.c<k> FROM (<let bodies>) AS e<n>)`, whose
# correlated references name the reading body's own alias; the let is never a
# CTE and every outer row, duplicates included, gets its own read.
CORRELATED = {
    "select": """query result:
    let matched:
        capture lhs
        from rhs
        where rhs.key == lhs.key and rhs.id > 0
        select:
            id
            key
    from lhs
    where lhs.id > 1
    select:
        a = lhs.id
        k = scalar matched.key
""",
    "where": """query result:
    let matched:
        capture lhs
        from rhs
        where rhs.key == lhs.key and rhs.id > 0
        select:
            id
            key
    from lhs
    where lhs.id == scalar matched.id
    select:
        a = lhs.id
""",
}
CORRELATED_SQL = {
    ("select", "postgres"): (
        'WITH "p0" ("c0", "c1") AS (SELECT "s1"."order.id" AS "c0", '
        '"s1"."key value" AS "c1" FROM "public"."phase66 lhs é" AS "s1" '
        'WHERE ("s1"."order.id" > CAST($1 AS pg_catalog.int8))) '
        'SELECT "t3"."c0" AS "a", (SELECT "e0"."c1" FROM '
        '(SELECT "t1"."c0" AS "c0", "t1"."c1" AS "c1" FROM '
        '(SELECT "s0"."order.id" AS "c0", "s0"."key value" AS "c1" '
        'FROM "public"."phase66 rhs é" AS "s0" '
        'WHERE (("s0"."key value" = "t3"."c1") AND '
        '("s0"."order.id" > CAST($2 AS pg_catalog.int8)))) AS "t1") AS "e0") '
        'AS "k" FROM "p0" AS "t3"'
    ),
    ("select", "mysql"): (
        "WITH `p0` (`c0`, `c1`) AS (SELECT `s1`.`order.id` AS `c0`, "
        "`s1`.`key value` AS `c1` FROM `phase66`.`phase66 lhs é` AS `s1` "
        "WHERE (`s1`.`order.id` > CAST(? AS SIGNED))) "
        "SELECT `t3`.`c0` AS `a`, (SELECT `e0`.`c1` FROM "
        "(SELECT `t1`.`c0` AS `c0`, `t1`.`c1` AS `c1` FROM "
        "(SELECT `s0`.`order.id` AS `c0`, `s0`.`key value` AS `c1` "
        "FROM `phase66`.`phase66 rhs é` AS `s0` "
        "WHERE ((`s0`.`key value` = `t3`.`c1`) AND "
        "(`s0`.`order.id` > CAST(? AS SIGNED)))) AS `t1`) AS `e0`) "
        "AS `k` FROM `p0` AS `t3`"
    ),
    ("where", "postgres"): (
        'WITH "p0" ("c0", "c1") AS (SELECT "s1"."order.id" AS "c0", '
        '"s1"."key value" AS "c1" FROM "public"."phase66 lhs é" AS "s1" '
        'WHERE ("s1"."order.id" = (SELECT "e0"."c0" FROM '
        '(SELECT "t1"."c0" AS "c0", "t1"."c1" AS "c1" FROM '
        '(SELECT "s0"."order.id" AS "c0", "s0"."key value" AS "c1" '
        'FROM "public"."phase66 rhs é" AS "s0" '
        'WHERE (("s0"."key value" = "s1"."key value") AND '
        '("s0"."order.id" > CAST($1 AS pg_catalog.int8)))) AS "t1") AS "e0"))) '
        'SELECT "t3"."c0" AS "a" FROM "p0" AS "t3"'
    ),
    ("where", "mysql"): (
        "WITH `p0` (`c0`, `c1`) AS (SELECT `s1`.`order.id` AS `c0`, "
        "`s1`.`key value` AS `c1` FROM `phase66`.`phase66 lhs é` AS `s1` "
        "WHERE (`s1`.`order.id` = (SELECT `e0`.`c0` FROM "
        "(SELECT `t1`.`c0` AS `c0`, `t1`.`c1` AS `c1` FROM "
        "(SELECT `s0`.`order.id` AS `c0`, `s0`.`key value` AS `c1` "
        "FROM `phase66`.`phase66 rhs é` AS `s0` "
        "WHERE ((`s0`.`key value` = `s1`.`key value`) AND "
        "(`s0`.`order.id` > CAST(? AS SIGNED)))) AS `t1`) AS `e0`))) "
        "SELECT `t3`.`c0` AS `a` FROM `p0` AS `t3`"
    ),
}


def _correlated(tmp_path: Path, target: str, shape: str, policy: str):
    item = probe.join_witness(target, CORRELATED[shape], policy=policy)
    return probe.build_case(tmp_path, item["source"], item["contract"], item["policy"])


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize("shape", sorted(CORRELATED))
@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
def test_a_correlated_scalar_read_renders_its_let_inline(
    tmp_path: Path, target: str, shape: str, policy: str
) -> None:
    from pietto._project import project_sql_plan_portable as transport

    checked, outcome = _correlated(tmp_path, target, shape, policy)
    document = json.loads(serialize_project_sql_emission(outcome))
    assert document["status"] == "VERIFIED", document
    expected = CORRELATED_SQL[shape, target]
    if policy == "preserve_literals":
        first, second = ("1", "0") if shape == "select" else ("0", None)
        expected = expected.replace("$1", first).replace("$2", str(second))
        expected = expected.replace("CAST(? AS", f"CAST({first} AS", 1)
        expected = expected.replace("CAST(? AS", f"CAST({second} AS", 1)
    assert document["sql"] == expected
    assert " LIMIT " not in document["sql"]
    plan = checked.plan
    assert type(plan) is ProjectSQLPlan
    (capture,) = plan.captures
    assert type(plan.expressions[capture.read.position]) is row.ProjectSQLRelationScalar
    # The let is never a CTE: its read opens the one derived table.
    quote = "`" if target == "mysql" else '"'
    assert document["sql"].count(f"(SELECT {quote}e0{quote}.") == 1
    assert document["sql"].count(f"{quote}p1{quote}") == 0
    if shape == "select":
        assert [c["nullable"] for c in document["columns"]] == [False, True]
    artifact = outcome.artifact
    assert artifact is not None
    kinds = [(r.kind, r.rule) for r in artifact.generated_requirements]
    captured = sum(
        1 for e in plan.expressions if type(e) is row.ProjectSQLCapturedField
    )
    assert kinds.count(("capture", "R11")) == captured == 1
    assert kinds.count(("inline_stage_use", "R11")) == 1
    assert kinds.count(("scalar", "R11")) == 1
    if policy == "bind_safe_literals":
        # The outer literal renders first; the inline let's follows its read.
        assert [(u.ordinal, u.server_index) for u in artifact.parameter_uses] == (
            [(0, 1), (1, 2)] if shape == "select" else [(0, 1)]
        )
    _observed(outcome)
    with pytest.raises(transport.TransportError) as refused:
        transport.build_project_sql_plan_portable(checked)
    assert refused.value.issue is transport.RuntimeIssue.UNSUPPORTED_VALUE


@pytest.mark.parametrize("target", TARGETS)
@pytest.mark.parametrize(
    "mutation", ("other_column", "inner_producer", "existence_kind", "not_null")
)
def test_a_forged_correlated_scalar_read_fails_the_verifiers(
    tmp_path: Path, target: str, mutation: str
) -> None:
    from dataclasses import replace

    from pietto._project.project_sql_emission_verification import (
        verify_row_bytes,
        verify_row_query,
    )

    _, outcome = _correlated(tmp_path, target, "select", "preserve_literals")
    artifact = outcome.artifact
    assert artifact is not None
    query = artifact.ast
    assert type(query) is SQLRowQuery and verify_row_query(artifact.request, query)
    final = query.bodies[-1]
    ((read, index),) = (
        (column.value, i)
        for i, column in enumerate(final.columns)
        if type(getattr(column, "value", None)) is rows.SQLBlockRead
    )
    inner = read.target.producer
    assert (read.column, inner.symbol, inner.cte_columns) == (1, None, ())
    # Valid-looking values: the let's other output, its own inner stage body,
    # an existence read of the same target, a NOT NULL read of the same carrier.
    forged = {
        "other_column": lambda: replace(read, column=0),
        "inner_producer": lambda: replace(
            read, target=replace(read.target, producer=inner.scan.body)
        ),
        "existence_kind": lambda: replace(read, kind="exists", column=None),
        "not_null": lambda: replace(
            read, realization=replace(read.realization, nullable=False)
        ),
    }[mutation]()
    columns = list(final.columns)
    columns[index] = replace(columns[index], value=forged)
    bodies = (*query.bodies[:-1], replace(final, columns=tuple(columns)))
    assert not verify_row_query(artifact.request, replace(query, bodies=bodies))
    # The bytes of the let's other output under the same alias are refused.
    q = '"' if target == "postgres" else "`"
    sql = artifact.rendered.sql.decode()
    corrupted = sql.replace(f"(SELECT {q}e0{q}.{q}c1{q}", f"(SELECT {q}e0{q}.{q}c0{q}")
    assert corrupted != sql
    changed = replace(artifact.rendered, sql=corrupted.encode("utf-8"))
    assert not verify_row_bytes(artifact.ast, changed)


# Owner decision 2026-10-15 (D70.05): a correlated scalar read of a let ending
# in ORDER BY and LIMIT is PostgreSQL only. The let's result body is one more
# derived table inside the read's own, which carries each ORDER BY key as an
# extra column: `(SELECT e<n>.c<k> FROM (SELECT ... FROM (<let bodies>) AS t<n>
# ORDER BY ... LIMIT <n>) AS e<n>)`. MySQL emission refuses the read before any
# SQL exists; the program itself is valid on both targets.
ORDERED = CORRELATED["select"].replace(
    "            key\n    from lhs",
    "            key\n        order by:\n            id desc\n        limit 1\n"
    "    from lhs",
)


def _ordered(tmp_path: Path, target: str, policy: str = "bind_safe_literals"):
    item = probe.join_witness(target, ORDERED, policy=policy)
    return probe.build_case(tmp_path, item["source"], item["contract"], item["policy"])


def _ordered_read(artifact):
    query = artifact.ast
    assert type(query) is SQLRowQuery
    final = query.bodies[-1]
    ((read, index),) = (
        (column.value, i)
        for i, column in enumerate(final.columns)
        if type(getattr(column, "value", None)) is rows.SQLBlockRead
    )
    return query, final, read, index


@pytest.mark.parametrize(
    "mutation", ("limit_value", "order_direction", "dropped_result", "named_result")
)
def test_a_forged_ordered_scalar_read_fails_the_verifiers(
    tmp_path: Path, mutation: str
) -> None:
    from dataclasses import replace

    from pietto._project.project_sql_emission_verification import (
        verify_project_sql_emission,
        verify_row_bytes,
        verify_row_query,
    )

    _, outcome = _ordered(tmp_path, "postgres")
    artifact = outcome.artifact
    assert artifact is not None
    query, final, read, _ = _ordered_read(artifact)
    result = read.target.producer
    assert result.limit is not None and result.order is not None
    # Valid-looking values: another static limit, the other direction, the
    # let's own projection (it has the read column too) and the name of the
    # statement's own CTE.
    changes = {
        "limit_value": [(result.limit, "value", 2)],
        "order_direction": [(result.order.items[0], "direction", "ASC")],
        "dropped_result": [(read.target, "producer", result.scan.body)],
        "named_result": [(result, "symbol", query.bodies[0].symbol)],
    }[mutation]
    originals = [(node, name, getattr(node, name)) for node, name, _ in changes]
    try:
        for node, name, value in changes:
            object.__setattr__(node, name, value)
        assert not verify_row_query(artifact.request, query)
    finally:
        for node, name, value in originals:
            object.__setattr__(node, name, value)
    assert verify_row_query(artifact.request, query)
    # The bytes of another limit or direction under the same tree are refused.
    sql = artifact.rendered.sql.decode()
    corrupted = (
        sql.replace(" LIMIT 1) AS ", " LIMIT 2) AS ")
        if mutation == "limit_value"
        else sql.replace(" DESC LIMIT 1)", " ASC LIMIT 1)")
    )
    assert corrupted != sql
    changed = replace(artifact.rendered, sql=corrupted.encode("utf-8"))
    assert not verify_row_bytes(artifact.ast, changed)
    assert not verify_project_sql_emission(
        replace(artifact, rendered=changed), artifact.request
    ).verified


def test_the_verifier_refuses_a_mysql_ordered_scalar_read_on_its_own(
    tmp_path: Path, monkeypatch
) -> None:
    # With the emission's own refusal lifted, the independent verifier still
    # refuses the MySQL tree, so no artifact exists.
    from pietto._project import project_sql_emission_ast as sql_ast

    monkeypatch.setattr(
        sql_ast, "ORDERED_INLINE_READ_TARGETS", frozenset({"postgres", "mysql"})
    )
    _, outcome = _ordered(tmp_path, "mysql")
    document = json.loads(serialize_project_sql_emission(outcome))
    assert outcome.artifact is None and document["status"] == "BLOCKED"
    assert [(b["code"], b["subject"]["detail"]) for b in document["blockers"]] == [
        ("PIE-B1008", "plan_ast_correspondence")
    ]

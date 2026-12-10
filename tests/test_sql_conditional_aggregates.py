"""SQL of the conditional count and sum of a group (Phase73 S02):
`sum(1 for o in group if TEST)` and `sum(o.f for o in group if TEST)`."""

from __future__ import annotations


import json

import pytest

import _pietto_sql_emission as probe


@pytest.fixture(autouse=True)
def _public_route(request, monkeypatch):
    """Each world builds through `pietto.compiler.compile_sql` (compile_case), but the forged-input tests."""
    if request.function.__name__ not in _FORGED_INPUT:
        monkeypatch.setattr(probe, "build_case", probe.compile_case)


@pytest.mark.parametrize("form", sorted(probe.G7_FORMS))
def test_mysql_g7_test_literals_stay_under_bind_safe_literals(tmp_path, form):
    """BB: a test literal is an aggregate argument's, which
    bind_safe_literals keeps in the SQL, so a form without a WHERE literal
    emits its preserve_literals SQL on both families, every reader
    accepting it; M1 to M3 bind their WHERE literal, a bind-safe `?`, and
    keep main's blockers on MySQL, PIE-B1004 at each sum."""
    body = probe.G7_FORMS[form]
    _, postgres = probe.s03_world(
        tmp_path / "postgres", "postgres", body, "bind_safe_literals"
    )
    _, mysql = probe.s03_world(tmp_path / "mysql", "mysql", body, "bind_safe_literals")
    postgres = json.loads(postgres)
    if form.startswith("M"):
        assert "$1" in postgres["sql"]
        blocked = json.loads(mysql)
        assert blocked["status"] == "BLOCKED"
        assert [(b["code"], b["subject"]["detail"]) for b in blocked["blockers"]] == [
            ("PIE-B1004", "sum_int_aggregate_range_proof_missing")
        ] * body.count("= sum(")
        return
    mysql = probe.decode_public(mysql)
    for target, document in (("postgres", postgres), ("mysql", mysql)):
        assert document["sql"] == probe.G7_FORM_SQL[form, target]


# Forged-input tests: ported to Rust by the forge-port lanes (owner 2026-12-07), kept until then.

_FORGED_INPUT = frozenset(
    {
        "test_mysql_g7_test_sign_belongs_to_the_unary_operator",
    }
)


def test_mysql_g7_test_sign_belongs_to_the_unary_operator(tmp_path):
    from dataclasses import replace

    from pietto._project.project_sql_emission_ast import SQLRowQuery
    from pietto._project.project_sql_emission_rows import mysql_sum_test

    _, outcome = probe.s03_world(tmp_path, "mysql", probe.G7_FORMS["T3"])
    assert outcome.artifact is not None
    assert type(outcome.artifact.ast) is SQLRowQuery
    comparison = outcome.artifact.ast.bodies[0].columns[0].delimiter
    left, minus = comparison.operands
    anchor = minus.operand
    assert anchor.operand.value == 5 and mysql_sum_test(comparison)
    negative = replace(anchor, operand=replace(anchor.operand, value=-5))
    for right in (negative, replace(minus, operand=negative)):
        assert not mysql_sum_test(replace(comparison, operands=(left, right)))

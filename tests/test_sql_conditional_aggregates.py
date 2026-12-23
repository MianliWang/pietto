"""SQL of the conditional count and sum of a group (Phase73 S02):
`sum(1 for o in group if TEST)` and `sum(o.f for o in group if TEST)`."""

from __future__ import annotations


import json

import pytest

import _pietto_sql_emission_public as emission_public
import _pietto_sql_emission_worlds as emission_worlds


@pytest.mark.parametrize("form", sorted(emission_worlds.G7_FORMS))
def test_mysql_g7_test_literals_stay_under_bind_safe_literals(tmp_path, form):
    """BB: a test literal is an aggregate argument's, which
    bind_safe_literals keeps in the SQL, so a form without a WHERE literal
    emits its preserve_literals SQL on both families, every reader
    accepting it; M1 to M3 bind their WHERE literal, a bind-safe `?`, and
    keep main's blockers on MySQL, PIE-B1004 at each sum."""
    body = emission_worlds.G7_FORMS[form]
    _, postgres = emission_worlds.s03_world(
        tmp_path / "postgres", "postgres", body, "bind_safe_literals"
    )
    _, mysql = emission_worlds.s03_world(
        tmp_path / "mysql", "mysql", body, "bind_safe_literals"
    )
    postgres = json.loads(postgres)
    if form.startswith("M"):
        assert "$1" in postgres["sql"]
        blocked = json.loads(mysql)
        assert blocked["status"] == "BLOCKED"
        assert [(b["code"], b["subject"]["detail"]) for b in blocked["blockers"]] == [
            ("PIE-B1004", "sum_int_aggregate_range_proof_missing")
        ] * body.count("= sum(")
        return
    mysql = emission_public.decode_public(mysql)
    for target, document in (("postgres", postgres), ("mysql", mysql)):
        assert document["sql"] == emission_worlds.G7_FORM_SQL[form, target]

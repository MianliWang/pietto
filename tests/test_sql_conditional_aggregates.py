"""SQL of the conditional count and sum of a group (Phase73 S02):
`sum(1 for o in group if TEST)` and `sum(o.f for o in group if TEST)`."""

from __future__ import annotations


import json

import pytest

import _pietto_sql_emission_public as emission_public
import _pietto_sql_emission_worlds as emission_worlds
from _pietto_sql_emission import compile_case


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
            ("PIE-B1004", "sum_range_proof_missing")
        ] * body.count("= sum(")
        return
    mysql = emission_public.decode_public(mysql)
    for target, document in (("postgres", postgres), ("mysql", mysql)):
        assert document["sql"] == emission_worlds.G7_FORM_SQL[form, target]


_LEVELS = """table per:
    from orders
    let i = items
    left join i on i.order_id == orders.id
    group by orders.id, orders.customer
    select:
        id = orders.id
        customer = orders.customer
        qty = sum(i.qty)
query result:
    from per
    group by customer
    select:
        customer
        total = sum(qty)
"""


_ORDERED = emission_worlds.S03_FORMS["C1"] + "    order by customer\n"


@pytest.mark.parametrize("body", (_ORDERED, _LEVELS))
def test_a_mysql_sum_reads_only_the_sources_of_its_query(tmp_path, body):
    """The project and the contract may hold a source of the same name in a module
    that the query does not read."""
    root = tmp_path / "alone"
    _, alone = emission_worlds.s03_world(root, "mysql", body)
    contract = json.loads((root / "contract.json").read_text(encoding="utf-8"))
    for source in list(contract["sources"]):
        twin = json.loads(json.dumps(source))
        twin["selector"]["module"] = "archive.pietto"
        twin["relation"]["name"] += " archive"
        contract["sources"].append(twin)
    files = {
        "main.pietto": (root / "main.pietto").read_text(encoding="utf-8"),
        "archive.pietto": emission_worlds.S03_HEADER.format(target="mysql"),
    }
    _, beside = compile_case(tmp_path / "beside", files, json.dumps(contract))
    assert (
        emission_public.decode_public(beside)["sql"]
        == emission_public.decode_public(alone)["sql"]
    )

"""`first` and `last` in SQL (Phase74 S12): PostgreSQL writes the first element
of an ordered `ARRAY_AGG`, `last` with every key direction flipped, in single
files and projects. A MySQL single file refuses both; a MySQL project writes
them over a ROW_NUMBER derived table in the Phase77 S13 statement class only.

Project verdicts are the independent public consumer's over the published
bytes, except the MySQL S13 forms, which emission, its verifier, compiled
replay and the pure observation boundary each judge from their own input; a
relation alias leaves no trace past the plan, and the pure boundary has no
header parameter."""

from __future__ import annotations

import json

import pytest

from _pietto_project_constants import table, write_project
from pietto import cli
from pietto.compiler import compile_sql
from pietto.execution import compile_query

FILE = """shape Sale:
    id: Int
    shop_id: Int
    plant: Text
    pot: Text | None
    price_cents: Int
    weight: Float | None
    sold_at: Timestamp
    sale_key = unique(id)
source sales: Sale = {target}.table("nursery.sales")
"""


def _emit_file(tmp_path, capsys, target: str, body: str) -> dict:
    path = tmp_path / "main.pietto"
    path.write_text(FILE.format(target=target) + body)
    cli.main(["emit-sql", "--dialect", target, str(path), "--format", "json"])
    return json.loads(capsys.readouterr().out)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    ("body", "code"),
    (
        (
            "query q:\n    from sales\n    select:\n        rest = weight % 0.1\n",
            "PIE-B1000",
        ),
        (
            "query q:\n    from sales\n    select:\n        rest = Float(1.0) % 0.1\n",
            "PIE-B1000",
        ),
        (
            "query q:\n    from sales\n    select:\n        rest = -Float(0.0) % 0.1\n",
            "PIE-B1000",
        ),
        (
            "query q:\n    from sales\n    select:\n        rest = weight % 0.0\n",
            "PIE-B1000",
        ),
        (
            "query q:\n    from sales\n    select:\n        total = count(weight % 0.1)\n",
            "PIE-B1000",
        ),
        (
            "def remainder(x: Float) -> Float: return x % 0.1\n"
            "query q:\n    from sales\n    select:\n        rest = remainder(weight)\n",
            None,
        ),
    ),
)
def test_single_file_float_remainder_remains_target_refused(
    tmp_path, capsys, target, body, code
):
    """E5's exact Float remainder is project-only until each target qualifies."""
    document = _emit_file(
        tmp_path,
        capsys,
        target,
        body,
    )

    assert document["artifacts"] == []
    assert document["diagnostics"]
    if code is not None:
        assert any(item["code"] == code for item in document["diagnostics"])


def test_postgres_writes_the_first_element_of_an_ordered_array_agg(
    tmp_path, capsys
) -> None:
    document = _emit_file(
        tmp_path,
        capsys,
        "postgres",
        "query q:\n    from sales\n    let t = sold_at\n"
        "    where weight is not None\n    group by shop_id\n    select:\n"
        "        shop_id\n        earliest = first(pot, order by t, id)\n"
        "        latest = last(plant, order by sold_at, id)\n"
        "        priciest = first(plant, order by price_cents desc, id)\n"
        "        lightest = last(plant, order by weight desc, sales.id)\n",
    )

    assert document["diagnostics"] == []
    assert [artifact["sql"] for artifact in document["artifacts"]] == [
        "SELECT\n"
        '    "shop_id" AS "shop_id",\n'
        '    (ARRAY_AGG("pot" ORDER BY "sold_at" ASC, "id" ASC))[1] AS "earliest",\n'
        '    (ARRAY_AGG("plant" ORDER BY "sold_at" DESC, "id" DESC))[1] AS "latest",\n'
        '    (ARRAY_AGG("plant" ORDER BY "price_cents" DESC, "id" ASC))[1] '
        'AS "priciest",\n'
        '    (ARRAY_AGG("plant" ORDER BY "weight" ASC, "sales"."id" DESC))[1] '
        'AS "lightest"\n'
        'FROM "nursery"."sales" AS "sales"\n'
        'WHERE "weight" IS NOT NULL\n'
        "GROUP BY\n"
        '    "shop_id"'
    ]


def test_postgres_first_over_a_whole_input_is_one_row(tmp_path, capsys) -> None:
    document = _emit_file(
        tmp_path,
        capsys,
        "postgres",
        "query q:\n    from sales\n    select:\n"
        "        latest = last(plant, order by sold_at, id)\n        n = count()\n",
    )

    assert [artifact["sql"] for artifact in document["artifacts"]] == [
        "SELECT\n"
        '    (ARRAY_AGG("plant" ORDER BY "sold_at" DESC, "id" DESC))[1] AS "latest",\n'
        '    COUNT(*) AS "n"\n'
        'FROM "nursery"."sales"'
    ]


def test_postgres_orders_by_an_enum_key_as_a_relation_does(tmp_path, capsys) -> None:
    """An order key may be any direct field a relation ORDER BY takes, an enum
    included, as for `string_agg`."""
    document = _emit_file(
        tmp_path,
        capsys,
        "postgres",
        "enum Grade:\n    low\n    high\nshape Pot:\n    id: Int\n"
        "    shop_id: Int\n    plant: Text\n    grade: Grade\n"
        '    pot_key = unique(id)\nsource pots: Pot = postgres.table("nursery.pots")\n'
        "query q:\n    from pots\n    group by shop_id\n    select:\n"
        "        shop_id\n        a = first(plant, order by grade, id)\n",
    )

    assert document["diagnostics"] == []
    assert [artifact["sql"] for artifact in document["artifacts"]] == [
        "SELECT\n"
        '    "shop_id" AS "shop_id",\n'
        '    (ARRAY_AGG("plant" ORDER BY "grade" ASC, "id" ASC))[1] AS "a"\n'
        'FROM "nursery"."pots"\n'
        "GROUP BY\n"
        '    "shop_id"'
    ]


@pytest.mark.parametrize("target", ("postgres", "duckdb"))
@pytest.mark.parametrize(
    ("value", "item", "refusal"),
    (
        ("id", "x = first(d, order by k)", None),
        ("id", 'x = string_agg(s, ",", order by k desc)', None),
        ("id + 1", 'x = string_agg(s, ",", order by k, id)', None),
        ("id + 1", "x = first(d, order by k)", "PIE-S2104"),
    ),
    ids=("first", "string_agg", "string_agg by a value", "first by a value"),
)
def test_a_project_orders_an_aggregate_by_the_field_that_a_let_names(
    tmp_path, target, value, item, refusal
) -> None:
    head = table(target).replace("    n: Int", "    t_key = unique(id)\n    n: Int")
    text = (
        f"{head}query q:\n    from t\n    let k = {value}\n    group by b\n"
        f"    select:\n        b\n        {item}\n"
    )
    request = {
        "module": "main.pietto",
        "kind": "query",
        "name": "q",
        "dialect": target,
        "emission_contract": "contract.json",
    }
    root = write_project(tmp_path / "project", {"main.pietto": text}, target)

    emission = compile_sql(root, **request)

    document = json.loads(emission.document)
    if refusal is not None:
        assert emission.status == "BLOCKED"
        assert refusal in emission.document.decode()
        return
    assert emission.status == "VERIFIED", document
    assert "ORDER BY" in document["sql"]
    compiled = compile_query(root, **request).emission
    assert compiled is not None and json.loads(compiled)["sql"] == document["sql"]


def test_mysql_has_no_ordered_first_or_last_yet(tmp_path, capsys) -> None:
    document = _emit_file(
        tmp_path,
        capsys,
        "mysql",
        "query q:\n    from sales\n    group by shop_id\n    select:\n"
        "        shop_id\n        latest = last(plant, order by sold_at, id)\n",
    )

    assert document["artifacts"] == []
    assert [
        (row["code"], row["location"]["line"], row["message"])
        for row in document["diagnostics"]
    ] == [
        (
            "PIE-B1000",
            FILE.count("\n") + 1,
            "MySQL SQL emission is not implemented for RelationIR: q. MySQL has no "
            "ordered first or last yet; emit with --dialect postgres",
        )
    ]


# Phase77 S13: MySQL `first` and `last` in the forms of the raw MySQL 8.4.12
# qualification (wave-b s13, campaign-20261111T1636Z).
# MySQL carriers the qualification did not use: INT, VARCHAR(255).


# Forged-input tests: ported to Rust by the forge-port lanes (owner 2026-12-07), kept until then.


# Phase77 S13: MySQL `first` and `last` in the forms of the raw MySQL 8.4.12
# qualification (wave-b s13, campaign-20261111T1636Z).


# MySQL carriers the qualification did not use: INT, VARCHAR(255).


# (emission laws forged, the pure boundary's refusal or None where a header
# parameter keeps the form outside its schema), over REFUSED_BODIES' form

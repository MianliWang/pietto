"""Real named chains, exact terminal scopes and independent public-byte checks."""

import json
import re

import pytest

import _pietto_cli_public as cli
import _pietto_sql_emission as probe
from _pietto_semantic_expressions import emitted_sql


def test_file_values_preserve_types_duplicates_and_empty_schema():
    statements = emitted_sql("""query seed:
    values(id: Int, label: Text | None, cost: Float, paid: Bool):
        1, "O'Brien", -0.5, True
        -9223372036854775808, None, -0.0, False
        1, "O'Brien", -0.5, True

table empty_seed:
    values(id: Int, label: Text | None)
""")
    assert list(statements) == ["seed", "empty_seed"]
    rows = statements["seed"]
    assert rows.count("CAST('O''Brien' AS TEXT)") == 2
    assert "CAST(-9223372036854775808 AS BIGINT)" in rows
    assert "CAST(NULL AS TEXT)" in rows
    assert "CAST('-0.0' AS DOUBLE PRECISION)" in rows
    assert "CAST(FALSE AS BOOLEAN)" in rows
    empty = statements["empty_seed"]
    assert 'CAST(NULL AS BIGINT) AS "id"' in empty
    assert 'CAST(NULL AS TEXT) AS "label"' in empty
    assert "WHERE FALSE" in empty


def test_file_local_relations_share_a_forward_read_without_exporting_it(tmp_path):
    source = """query result:
    let kept:
        from seed
        where amount > 0
        select id
    let seed:
        values(id: Int, amount: Int):
            1, 10
            1, 20
            2, 0
    from kept
    let other = kept
    inner join other on kept.id == other.id
    select id = kept.id
"""
    run = cli.emit_sql(tmp_path, source, "postgres", "--format", "json")
    assert run.code == 0, run.json["diagnostics"]
    (artifact,) = run.json["artifacts"]
    assert artifact["name"] == "result"
    sql = artifact["sql"]
    assert sql.count("VALUES") == sql.count("WHERE") == 1
    assert sql.index("VALUES") < sql.index("WHERE") < sql.index("INNER JOIN")


def test_file_local_names_belong_to_their_declaring_relation():
    def block(name, value):
        return f"""table {name}:
    let seed:
        values(id: Int):
            {value}
    from seed
    select id
"""

    statements = emitted_sql(
        block("first_rows", 11)
        + block("next_rows", 22)
        + """query combined:
    from first_rows
    let more = next_rows
    cross join more
    select:
        a = first_rows.id
        b = more.id
"""
    )
    for name, read in (
        ("first_rows", [11]),
        ("next_rows", [22]),
        ("combined", [11, 22]),
    ):
        sql = statements[name]
        for value in (11, 22):
            assert sql.count(f"CAST({value} AS BIGINT)") == int(value in read)


def test_file_local_cte_cannot_hide_a_physical_table():
    source = """shape R:
    id: Int
source rows: R = postgres.table("items")
query result:
    let picked:
        from rows
        select id
    from picked
    let other = rows
    cross join other
    select a = picked.id, b = other.id
"""
    # Use the name this emitter chose, without fixing its private spelling.
    first = re.match(r'WITH "([^"]+)" AS', emitted_sql(source)["result"])
    assert first is not None
    physical = f'"{first.group(1)}"'
    sql = emitted_sql(source.replace('"items"', physical))["result"]
    assert not sql.startswith(f"WITH {physical} AS")
    assert f"FROM {physical}" in sql and f"CROSS JOIN {physical}" in sql


def test_invalid_file_values_leave_no_partial_sql(tmp_path):
    source = """query seed:
    values(id: Int):
        1
query invalid:
    values(id: Int):
        None
"""
    run = cli.emit_sql(tmp_path, source, "postgres", "--format", "json")
    assert (run.code, run.codes, run.json["artifacts"]) == (1, ["PIE-S2364"], [])
    assert run.json["diagnostics"][0]["location"]["line"] == 6


def test_file_closed_relation_filters_physical_rows():
    statements = emitted_sql("""shape Order:
    id: Int
    amount: Int
source orders: Order = postgres.table("orders")
query report:
    let paid:
        from orders
        where amount > 0
        select id
    from paid
    select id
    order by id
""")
    assert list(statements) == ["report"]
    sql = statements["report"]
    assert 'FROM "orders"' in sql
    assert sql.index('WHERE "amount" > 0') < sql.index("ORDER BY")


def test_file_aggregates_local_relations():
    statements = emitted_sql("""query totals:
    let local:
        values(id: Int):
            2
            4
            2
    from local
    group by id
    select:
        id
        n = count()
        big = any(o.id > 3 for o in group)
        small = all(o.id < 3 for o in group)

query empty_total:
    let local:
        values(id: Int)
    from local
    select total = sum(local.id)
""")
    sql = statements["totals"]
    assert sql.count("CAST(2 AS BIGINT)") == 2
    assert sql.index("VALUES") < sql.index('COUNT(*) AS "n"') < sql.index("GROUP BY")
    assert '(COUNT(CASE WHEN "id" > 3 THEN 1 END) > 0) AS "big"' in sql
    assert '(COUNT(CASE WHEN "id" < 3 THEN NULL ELSE 1 END) = 0) AS "small"' in sql
    empty = statements["empty_total"]
    assert (
        empty.index("WHERE FALSE") < empty.index("SUM(") < empty.index('"local"."id"')
    )


@pytest.mark.parametrize(
    ("output", "code"),
    [
        ("big = any(o.amount > 10 for o in group)", "PIE-S2334"),
        ("big = not any(o.amount > 10 for o in group)", "PIE-S2310"),
        ("any(o.amount > 10 for o in group)", "PIE-S2313"),
    ],
)
def test_a_misused_group_test_reports_nothing_about_the_values_relations(
    tmp_path, output, code
):
    source = f"""table orders:
    values(customer: Int, amount: Int):
        1, 20

table customers:
    values(id: Int, name: Text):
        1, "Ann"

query big_orders:
    from orders
    inner join customers on orders.customer == customers.id
    group by customers.name
    select:
        name = customers.name
        {output}
"""
    run = cli.emit_sql(tmp_path, source, "postgres", "--format", "json")
    assert (run.code, run.codes, run.json["artifacts"]) == (1, [code], [])


@pytest.mark.parametrize("dialect", ["mysql", "sqlite"])
def test_other_file_emitters_keep_relation_block_refusals(tmp_path, dialect):
    source = """query q:
    let seed:
        values(id: Int)
    from seed
    select id
"""
    run = cli.emit_sql(tmp_path, source, dialect, "--format", "json")
    assert (run.code, run.codes, run.json["artifacts"]) == (
        1,
        ["PIE-S2345", "PIE-S2347"],
        [],
    )


@pytest.fixture(scope="module")
def built(tmp_path_factory):
    cache = {}

    def build(target="postgres", case="M_named_chain", variant="table_bag"):
        key = target, case, variant
        if key not in cache:
            item = probe.fixture(*key)
            _, outcome = probe.compile_case(
                tmp_path_factory.mktemp("named-emission"),
                item["source"],
                item["contract"],
                item["policy"],
            )
            cache[key] = item, outcome
        return cache[key]

    return build


@pytest.mark.parametrize(
    "mutation",
    (
        "forward_reference",
        "alias_capture",
        "immediate_terminal",
        "physical_provenance",
        "coordinated_requirements",
        "range",
        "premise",
    ),
)
def test_independent_named_public_consumer_rejects_mutations(built, mutation):
    _, outcome = built()
    document = json.loads(outcome)
    if mutation == "forward_reference":
        document["sql"] = document["sql"].replace('FROM "p0"', 'FROM "p1"')
    elif mutation == "alias_capture":
        document["sql"] = document["sql"].replace('"s1"', '"s0"')
    elif mutation == "immediate_terminal":
        interval = next(
            r
            for r in document["ranges"]
            if r["role"] == "column" and r["subject"]["kind"] == "result_port"
        )
        interval["subject"] = {"kind": "source_port", "position": 0}
    elif mutation == "physical_provenance":
        document["columns"][0]["correspondence"]["source_port"]["position"] = 0
    elif mutation == "coordinated_requirements":
        document["requirements"] = []
    elif mutation == "premise":
        next(r for r in document["requirements"] if r["kind"] == "cte_definition")[
            "premises"
        ] = []
    else:
        document["ranges"][0]["end"] = True
    with pytest.raises(ValueError):
        probe.decode_public(probe.encoded(document))


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_statement_premise_in_source_description_is_consumed(built, target, tmp_path):
    item, _ = built(target)
    contract = json.loads(item["contract"])
    naming = contract["environment"].pop()
    assert naming["key"] == "identifier_case"
    contract["sources"][0]["premises"].append(naming)
    _, data = probe.compile_case(
        tmp_path, item["source"], probe.encoded(contract), item["policy"]
    )
    public = probe.decode_public(data)
    assert public["status"] == "VERIFIED"
    assert all(
        r["premises"] == [4]
        for r in public["requirements"]
        if r["denominator"] == "generated" and r["rule"] == "R03"
    )

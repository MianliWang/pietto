"""Real named chains, exact terminal scopes and independent public-byte checks."""

import json
import re
from itertools import pairwise

import pytest

import _pietto_cli_public as cli
import _pietto_sql_emission as probe
import _pietto_sql_emission_public as emission_public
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
        emission_public.decode_public(probe.encoded(document))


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
    public = emission_public.decode_public(data)
    assert public["status"] == "VERIFIED"
    assert all(
        r["premises"] == [4]
        for r in public["requirements"]
        if r["denominator"] == "generated" and r["rule"] == "R03"
    )


# Each names the table before it `{p}`.
DOUBLED = "    from {p}\n    select id, v = coalesce(v, v)\n"
PADDED = '    from {p}\n    select id, v = lpad(v, 8, "x")\n'
COPIED = "    from {p}\n    select id, v\n"
JOINED = """    from {p}
    let o = {p}
    inner join o on {p}.id == o.id
    select id = {p}.id, v = o.v
"""
# PostgreSQL writes `v BETWEEN 'a' AND 'k'` with two copies of `v`; MySQL
# computes the first argument of NULLIF twice.
BETWEEN = '    from {p}\n    select id, v = "x" if "a" <= v <= "k" else "y"\n'
NULLIF = '    from {p}\n    select id, v = nullif(v, "x")\n'
# A MySQL file holds the text of each function seven times, a project that of `upper`
# four times and that of `lower` once.
LOWERED = "    from {p}\n    select id, v = lower(v)\n"
RAISED = "    from {p}\n    select id, v = upper(v)\n"
SWAPPED = "    from {p}\n    select id, v = lower(upper(v))\n"

# MySQL SQL writes each operand of a Float `*` or `/` three or four times. `round`,
# `min` and `max` copy their values; the later copies stand without that guard.
GUARDED = "    from {{p}}\n    select id, w, v = {}\n"
BESIDE_A_JOIN = (
    "    from {p}\n    let s = rows\n    left join s on s.id == {p}.id\n"
    "    select {p}.id, w = {p}.w, v = {p}.v * {p}.w\n"
)


def chained(head, steps, step, value="text"):
    """`t0` over `rows`, then one table per step; the last is `result`."""
    names = ["t0", *(f"t{n}" for n in range(1, steps)), "result"]
    tables = [
        f"table {name}:\n{step.format(p=before)}" for before, name in pairwise(names)
    ]
    first = f"table t0:\n    from rows\n    select id, v = {value}\n"
    return head + first + "".join(tables)


@pytest.mark.parametrize(
    "target,step,held,reason",
    (
        ("postgres", DOUBLED, 15, "more than 100000 expression nodes in one SELECT"),
        ("mysql", DOUBLED, 15, "more than 100000 expression nodes in one SELECT"),
        # Its SQL holds the text three times.
        ("postgres", PADDED, 9, "more than 100000 expression nodes in one SELECT"),
        ("mysql", COPIED, 63, "nests more than 64 SELECTs"),
        ("mysql", JOINED, 11, "makes more than 30000 SELECTs of its SQL"),
        ("postgres", BETWEEN, 14, "more than 100000 expression nodes in one SELECT"),
        ("mysql", NULLIF, 15, "more than 100000 expression nodes in one SELECT"),
        ("mysql", LOWERED, 5, "more than 100000 expression nodes in one SELECT"),
        ("mysql", RAISED, 5, "more than 100000 expression nodes in one SELECT"),
        ("mysql", SWAPPED, 2, "more than 100000 expression nodes in one SELECT"),
        *(
            ("mysql", GUARDED.format(value), held, "grows least as one expression")
            for value, held in (
                ("v * w", 8),
                ("v * w * w", 5),
                ("v * w * w * w", 4),
                ("v / w", 7),
                ("round(v * w)", 4),
                ("round(v * w * 0.9)", 4),
                ("min(v * w, w)", 6),
                ("max(w, v * w)", 4),
            )
        ),
        ("mysql", BESIDE_A_JOIN, 8, "grows least as one expression"),
    ),
)
def test_file_relation_past_a_limit_of_its_server_is_refused_alone(
    tmp_path, target, step, held, reason
):
    head = f"""shape Row:
    id: Int
    text: Text | None
    ratio: Float
source rows: Row = {target}.table("rows")
"""
    value = "ratio, w = ratio" if "id, w" in step else "text"
    run = cli.emit_sql(
        tmp_path, chained(head, held + 1, step, value), target, "--format", "json"
    )
    assert [a["name"] for a in run.json["artifacts"]] == [
        f"t{n}" for n in range(held + 1)
    ]
    assert (run.code, run.codes) == (1, ["PIE-B1000"])
    backend = {"postgres": "PostgreSQL", "mysql": "MySQL"}[target]
    (refusal,) = run.json["diagnostics"]
    start = f"{backend} SQL emission refuses RelationIR: result. "
    assert refusal["message"].startswith(start)
    assert reason in refusal["message"]
    # Only SQL that holds a guard speaks of it.
    assert ("a Float `*` or `/`" in refusal["message"]) == ("id, w" in step)


@pytest.mark.parametrize(
    "target,step,held,detail",
    (
        ("postgres", DOUBLED, 15, "merged_expression_limit_exceeded"),
        ("mysql", DOUBLED, 15, "merged_expression_limit_exceeded"),
        ("postgres", COPIED, 64, None),
        ("mysql", COPIED, 63, "select_nesting_limit_exceeded"),
        ("mysql", JOINED, 11, "relation_copy_limit_exceeded"),
        ("postgres", BETWEEN, 13, "merged_expression_limit_exceeded"),
        ("mysql", BETWEEN, 13, None),
        ("mysql", NULLIF, 15, "merged_expression_limit_exceeded"),
        ("postgres", NULLIF, 15, None),
        ("mysql", LOWERED, 15, None),
        ("mysql", RAISED, 6, "merged_expression_limit_exceeded"),
        *(
            (
                "mysql",
                GUARDED.format(value),
                held,
                "merged_expression_limit_exceeded",
            )
            for value, held in (("v * w", 8), ("v * w * w * w", 4), ("v / w", 7))
        ),
        ("postgres", GUARDED.format("v * w"), 12, None),
    ),
)
def test_project_statement_past_a_limit_of_its_server_is_blocked(
    built, tmp_path, target, step, held, detail
):
    item, _ = built(target)
    head = item["source"].partition("table first:")[0]
    value = "ratio, w = ratio" if "id, w" in step else "text"

    def emit(steps):
        _, document = probe.compile_case(
            tmp_path / str(steps), chained(head, steps, step, value), item["contract"]
        )
        return json.loads(document)

    assert emit(held)["status"] == "VERIFIED"
    past = emit(held + 1)
    if detail is None:
        assert past["status"] == "VERIFIED"
        return
    assert past["status"] == "BLOCKED"
    (blocker,) = past["blockers"]
    assert (blocker["code"], blocker["subject"]["detail"]) == ("PIE-B1007", detail)
    guards = "MySQL SQL also writes each operand of a Float `*` or `/`"
    merged = detail == "merged_expression_limit_exceeded"
    assert (guards in blocker["suggestion"]) == (target == "mysql" and merged)


def test_a_server_limit_is_reported_for_a_query_of_the_wider_mysql_forms(
    built, tmp_path
):
    item, _ = built("mysql")
    head = item["source"].partition("table first:")[0]

    def blockers(steps):
        grouped = chained(head, steps, COPIED).replace(
            f"    from t{steps - 1}\n    select id, v\n",
            f"    from t{steps - 1}\n    group by v\n    select v, total = sum(id)\n",
        )
        _, document = probe.compile_case(
            tmp_path / str(steps), grouped, item["contract"]
        )
        return [
            b["subject"]["detail"] for b in json.loads(document).get("blockers", ())
        ]

    # The grouped query is two SELECTs.
    assert blockers(62) == []
    assert blockers(63) == ["select_nesting_limit_exceeded"]


def united(head, steps, where):
    """Twelve tables of `rows` under one UNION ALL, then `steps` tables that
    double `v`, then `result`, which filters `v` when `where`."""
    arms = [f"a{n}" for n in range(12)]
    text = head + "".join(
        f"table {arm}:\n    from rows\n    where id > {n}\n    select id, v = text\n"
        for n, arm in enumerate(arms)
    )
    text += f"table t0:\n    union all {', '.join(arms)}\n"
    text += "".join(
        f"table t{n}:\n    from t{n - 1}\n    select id, v = coalesce(v, v)\n"
        for n in range(1, steps + 1)
    )
    test = '    where v != "x"\n' if where else ""
    return text + f"table result:\n    from t{steps}\n{test}    select id, v\n"


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_filter_counts_once_for_each_operand_of_a_union(built, tmp_path, target):
    item, _ = built(target)
    head = item["source"].partition("table first:")[0]

    def status(steps, where):
        _, document = probe.compile_case(
            tmp_path / f"{steps}-{where}", united(head, steps, where), item["contract"]
        )
        return json.loads(document)["status"]

    # The server writes the filter into each of the twelve SELECTs.
    assert status(12, True) == "VERIFIED"
    assert status(13, True) == "BLOCKED"
    assert status(13, False) == "VERIFIED"


# Steps that double `v`, then what reads the last of them.
WINDOWED = """    from {p}
    let w = coalesce(v, v + 1)
    select:
        id
        v = w
        r = row_number() window(partition by w order by id)
        s = row_number() window(order by id)
"""
GROUPED = """    from {p}
    let w = coalesce(v, v)
    group by id, w
    select id, v = w, n = count()
"""
KEPT_ABOVE = {
    # A filter goes below a window only on a key of the partitions of all.
    "windows": (WINDOWED, "    from {last}\n    where v > 0\n    select id, v\n", "id"),
    # A test that is not strict stops at the outer join.
    "outer": (
        GROUPED,
        """    from rows
    left join {last} on rows.id == {last}.id
    where {last}.v is None
    select id = rows.id, w = {last}.v
""",
        "text",
    ),
}


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("shape", sorted(KEPT_ABOVE))
def test_a_filter_that_stays_above_the_steps_does_not_grow_with_them(
    built, tmp_path, target, shape
):
    step, last, value = KEPT_ABOVE[shape]
    steps = 18
    file_head = f"""shape Row:
    id: Int
    text: Text | None
source rows: Row = {target}.table("rows")
"""
    item, _ = built(target)
    project_head = item["source"].partition("table first:")[0]

    def text(head):
        body = chained(head, steps, step, value)
        return body.replace("table result:", f"table t{steps}:") + (
            "table result:\n" + last.format(last=f"t{steps}")
        )

    run = cli.emit_sql(tmp_path, text(file_head), target, "--format", "json")
    assert (run.code, run.codes) == (0, [])
    _, document = probe.compile_case(
        tmp_path / "project", text(project_head), item["contract"]
    )
    assert json.loads(document)["status"] == "VERIFIED"


# What makes the outer join an inner one, so that the test of None goes below
# it into the steps: its negation, an inner join or an `any(...)` on that side.
MADE_INNER = {
    "not": ("", "not ({last}.v is None)"),
    "join": ("    inner join t0 on t0.id == {last}.id\n", "{last}.v is None"),
    "any": ("", "{last}.v is None and any(r.id == {last}.id for r in rows)"),
}


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("shape", sorted(MADE_INNER))
def test_a_filter_below_an_outer_join_that_the_query_makes_inner_grows(
    built, tmp_path, target, shape
):
    join, where = MADE_INNER[shape]
    steps = 18
    last = f"t{steps}"
    query = f"""table result:
    from rows
    left join {last} on rows.id == {last}.id
{join.format(last=last)}    where {where.format(last=last)}
    select id = rows.id, w = {last}.v
"""
    file_head = f"""shape Row:
    id: Int
    text: Text | None
source rows: Row = {target}.table("rows")
"""
    item, _ = built(target)
    project_head = item["source"].partition("table first:")[0]

    def text(head):
        body = chained(head, steps, GROUPED, "text")
        return body.replace("table result:", f"table {last}:") + query

    run = cli.emit_sql(tmp_path, text(file_head), target, "--format", "json")
    assert (run.code, run.codes) == (1, ["PIE-B1000"])
    _, document = probe.compile_case(
        tmp_path / "project", text(project_head), item["contract"]
    )
    (blocker,) = json.loads(document)["blockers"]
    assert blocker["subject"]["detail"] == ("merged_expression_limit_exceeded")


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    ("where", "kept_on"),
    (
        # PostgreSQL simplifies these tests of the nullable side into strict
        # ones before it decides whether the outer join stays one; MySQL
        # tests them as they stand.
        ("({last}.v is None) in (False,)", {"mysql"}),
        ("({last}.v is None) not in (True,)", {"mysql"}),
        ("nullif({last}.v, None) > 1", {"mysql"}),
        ("({last}.v if True else 0) > 1", {"mysql"}),
        ("(0 if False else {last}.v) > 1", {"mysql"}),
        ("({last}.v if 1 == 1 else 0) > 1", {"mysql"}),
        ("{last}.v > 1 if only_big else True", {"mysql"}),
        # PostgreSQL keeps these two at the join, but the count keeps only the
        # forms that it was measured to keep there.
        ("({last}.v is None) in (False, False)", {"mysql"}),
        ("coalesce({last}.v, None) > 1", {"mysql"}),
        # A CASE on MySQL.
        ('lpad(Text({last}.v), 8, "x") != "a"', {"mysql"}),
        # An IF whose two values are None there.
        ('upper(concat(Text({last}.v), "ɐ")) != "a"', set()),
        ('upper(Text({last}.v)) != "a"', set()),
        ("{last}.v is None", {"postgres", "mysql"}),
        ("({last}.v if {last}.id > 0 else {last}.v) > 1", {"postgres", "mysql"}),
        # Only PostgreSQL keeps an `or` with a test of None at the join.
        ("{last}.v > 1 or {last}.v is None", {"postgres"}),
    ),
)
def test_a_filter_that_the_server_simplifies_goes_below_the_outer_join(
    tmp_path, target, where, kept_on
):
    steps = 18
    last = f"t{steps}"
    head = f"""only_big: Bool = True
shape Row:
    id: Int
    text: Text | None
source rows: Row = {target}.table("rows")
"""
    body = chained(head, steps, GROUPED, "id").replace(
        "table result:", f"table {last}:"
    )
    query = f"""table result:
    from rows
    left join {last} on rows.id == {last}.id
    where {where.format(last=last)}
    select id = rows.id, w = {last}.v
"""
    run = cli.emit_sql(tmp_path, body + query, target, "--format", "json")
    kept = target in kept_on
    assert (run.code, run.codes) == ((0, []) if kept else (1, ["PIE-B1000"]))


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_an_order_by_expression_of_an_output_name_reads_its_value_again(
    tmp_path, target
):
    head = f"""shape Row:
    id: Int
    text: Text | None
source rows: Row = {target}.table("rows")
"""
    # 65,535 nodes, which an ORDER BY of the name does not compute again.
    body = chained(head, 15, DOUBLED).replace("table result:", "table t15:")

    def codes(order):
        query = f"table result:\n    from t15\n    select id, v\n    order by {order}\n"
        return cli.emit_sql(tmp_path, body + query, target, "--format", "json").codes

    assert codes("v, id") == []
    assert codes("v is None, id") == ["PIE-B1000"]

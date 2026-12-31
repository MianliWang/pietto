"""Real named chains, exact terminal scopes and independent public-byte checks."""

import json
import re
import time
import subprocess
import sys
from itertools import pairwise, product

import pytest

import _pietto_cli_public as cli
import _pietto_sql_emission as probe
import _pietto_sql_emission_public as emission_public
from _pietto_semantic_expressions import emitted_sql
from _pietto_sql_emission_document import without_alias_digest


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


def test_mysql_file_values_keep_their_types_and_join_a_table():
    """The cells are those of a project's VALUES: signed 64 bits, binary text, exact doubles."""
    source = """shape Row:
    id: Int
    note: Text | None
    weight: Float
source rows: Row = mysql.table("rows")
query seed:
    values(id: Int, label: Text | None, cost: Float, paid: Bool):
        1, "O'Brien", -0.5, True
        -9223372036854775808, None, -0.0, False
query empty_seed:
    values(id: Int, label: Text | None)
query joined:
    let kept:
        from rows
        where id > 0
        select id, note
    from kept
    inner join seed on note == label
    left join empty_seed on empty_seed.id == kept.id
    select a = kept.id, cost, none = empty_seed.label
query priced:
    values(price: Decimal(12, 3) | None):
        1.5
        None
query near:
    from rows
    inner join seed on weight == cost
    select rows.id
"""
    statements = emitted_sql(source, "mysql")
    assert list(statements) == ["seed", "empty_seed", "joined", "priced", "near"]
    text = "AS CHAR CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin"
    assert (
        "(VALUES ROW(CAST(1 AS SIGNED), "
        f"CAST('O''Brien' {text}, CAST(-0.5e0 AS DOUBLE), CAST(TRUE AS SIGNED)), "
        f"ROW(CAST(-9223372036854775808 AS SIGNED), CAST(NULL {text}, "
        "CAST(-0.0e0 AS DOUBLE), CAST(FALSE AS SIGNED))) "
        "AS `v` (`id`, `label`, `cost`, `paid`)"
    ) in statements["seed"]
    empty = statements["empty_seed"]
    assert (
        f"(SELECT CAST(NULL AS SIGNED) AS `id`, CAST(NULL {text} AS `label` WHERE FALSE)"
        in empty
    )
    joined = statements["joined"]
    assert joined.count("VALUES ROW(") == joined.count("WHERE FALSE") == 1
    assert joined.count("FROM `rows`") == 1
    assert (
        "(VALUES ROW(CAST(1.500 AS DECIMAL(12, 3))), ROW(CAST(NULL AS DECIMAL(12, 3))))"
        in statements["priced"]
    )
    # MySQL stores these rows, and its MEMORY tables keep -0.0 apart from 0.0.
    assert "ON (`rows`.`weight` + 0) = (`seed`.`cost` + 0)" in statements["near"]


@pytest.mark.parametrize(
    ("columns", "cells", "reason"),
    [
        # MySQL has no such type (ERROR 1425).
        (
            "i: Int, d: Decimal(40, 35)",
            "1, 1.25",
            "MySQL holds at most 30 decimal places: the VALUES column d has 35",
        ),
        ("d: Decimal(38, 31) | None", "", "the VALUES column d has 31"),
        ("d: Decimal(40, 30)", "1.25", None),
        # MySQL refuses the table of these columns (ERROR 1060).
        (
            "n: Int, N: Int",
            "1, 2",
            "The VALUES columns n and N have names that MySQL compares without case; "
            "rename one of them",
        ),
        ("n: Int, N: Int", "", "The VALUES columns n and N have names"),
        ("n: Int, m: Int", "1, 2", None),
    ],
)
def test_mysql_file_values_refuse_columns_that_mysql_does_not_take(
    tmp_path, columns, cells, reason
):
    body = f":\n        {cells}\n" if cells else "\n"
    source = f"query q:\n    values({columns}){body}"
    run = cli.emit_sql(tmp_path, source, "mysql", "--format", "json")
    if reason is None:
        assert (run.code, run.codes) == (0, [])
        return
    assert (run.code, run.codes, run.json["artifacts"]) == (1, ["PIE-B1000"], [])
    assert reason in run.json["diagnostics"][0]["message"]


@pytest.mark.parametrize(
    ("body", "code"),
    [
        # `any(...)` beside a local relation stays refused, as in a PostgreSQL file.
        (
            "    from seed\n    where any(id == n for r in rows)\n    select n\n",
            "PIE-S2334",
        ),
        ("    from seed\n    select n, m = nosuch\n", "PIE-S2102"),
        ("    from rows\n    select id\n", "PIE-S2359"),
    ],
)
def test_mysql_file_local_relations_keep_the_rules_of_a_file(tmp_path, body, code):
    source = f"""shape Row:
    id: Int
source rows: Row = mysql.table("rows")
query q:
    let seed:
        values(n: Int):
            1
{body}"""
    run = cli.emit_sql(tmp_path, source, "mysql", "--format", "json")
    assert (run.code, run.codes, run.json["artifacts"]) == (1, [code], [])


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
        ("big = not any(o.amount > 10 for o in group)", "PIE-S2334"),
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
def test_each_file_target_reads_a_relation_let_without_exporting_it(tmp_path, dialect):
    source = f"""shape Order:
    id: Int
    amount: Int
source orders: Order = {dialect}.table("orders")
query report:
    let paid:
        from orders
        where amount > 0
        select id
    from paid
    select id
"""
    run = cli.emit_sql(tmp_path, source, dialect, "--format", "json")
    assert run.code == 0, run.json["diagnostics"]
    (artifact,) = run.json["artifacts"]
    sql = artifact["sql"]
    assert artifact["name"] == "report" and sql.startswith("WITH `")
    assert (
        sql.index("FROM `orders`") < sql.index("`amount` > 0") < sql.index(")\nSELECT")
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
KEYED = "    from {p}\n    select id, k, v = coalesce(v, v)\n"
PADDED = '    from {p}\n    select id, v = lpad(v, 8, "x")\n'
COPIED = "    from {p}\n    select id, v\n"
JOINED = """    from {p}
    let o = {p}
    inner join o on {p}.id == o.id
    select id = {p}.id, v = o.v
"""
# MySQL would run its JOINs again in the next table.
RERUN = """    from {p}
    let a = {p}
    left join a on {p}.id == a.id
    let b = {p}
    left join b on {p}.id == b.id
    select id = {p}.id, v = b.v
"""
# PostgreSQL writes `v BETWEEN 'a' AND 'k'` with two copies of `v`; MySQL
# computes the first argument of NULLIF twice.
BETWEEN = '"x" if "a" <= {} <= "k" else "y"'
NULLIF = 'nullif({}, "x")'
# A MySQL file holds the text of each function seven times, a project that of `upper`
# four times and that of `lower` once.
LOWERED = "    from {p}\n    select id, v = lower(v)\n"
RAISED = "    from {p}\n    select id, v = upper(v)\n"
SWAPPED = "    from {p}\n    select id, v = lower(upper(v))\n"

# MySQL SQL writes each operand of a Float `*` or `/` three or four times. `round`,
# `min` and `max` copy their values; the later copies stand without that guard.
GUARDED = "    from {{p}}\n    select id, w, v = {}\n"


def chained(head, steps, step, value="text"):
    """`t0` over `rows`, then one table per step; the last is `result`."""
    names = ["t0", *(f"t{n}" for n in range(1, steps)), "result"]
    tables = [
        f"table {name}:\n{step.format(p=before)}" for before, name in pairwise(names)
    ]
    first = f"table t0:\n    from rows\n    select id, v = {value}\n"
    return head + first + "".join(tables)


def file_head(target):
    return f"""shape Row:
    id: Int
    text: Text | None
    ratio: Float
    id_key = unique(id)
source rows: Row = {target}.table("rows")
"""


# What PostgreSQL SQL starts a relation with that is kept apart and not stored.
APART = '(WITH "__pietto_apart" AS (SELECT 1)'


def stored(sql):
    """The relations that the server must store: MySQL by a LIMIT of every row."""
    return sql.count(" AS MATERIALIZED (") + sql.count("LIMIT 18446744073709551615")


def kept(sql):
    """The relations that the server must keep apart, stored or not."""
    return sql.count(APART) + stored(sql)


@pytest.mark.parametrize(
    "target,step,held,reason",
    (
        ("mysql", COPIED, 63, "nests more than 64 SELECTs"),
        ("mysql", JOINED, 9, "and here more than 1024 times, the most that it takes"),
        ("mysql", RERUN, 5, "and here more than 1024 times, the most that it takes"),
    ),
)
def test_file_relation_past_a_limit_of_its_server_is_refused_alone(
    tmp_path, target, step, held, reason
):
    program = chained(file_head(target), held + 1, step)
    run = cli.emit_sql(tmp_path, program, target, "--format", "json")
    assert [a["name"] for a in run.json["artifacts"]] == [
        f"t{n}" for n in range(held + 1)
    ]
    assert (run.code, run.codes) == (1, ["PIE-B1000"])
    backend = {"postgres": "PostgreSQL", "mysql": "MySQL"}[target]
    (refusal,) = run.json["diagnostics"]
    start = f"{backend} SQL emission refuses RelationIR: result. "
    assert refusal["message"].startswith(start)
    assert reason in refusal["message"]


@pytest.mark.parametrize(
    "target,step,held,detail",
    (
        ("postgres", COPIED, 64, None),
        ("mysql", COPIED, 63, "select_nesting_limit_exceeded"),
        ("mysql", JOINED, 8, "relation_copy_limit_exceeded"),
        ("mysql", RERUN, 5, "relation_copy_limit_exceeded"),
    ),
)
def test_project_statement_past_a_limit_of_its_server_is_blocked(
    built, tmp_path, target, step, held, detail
):
    item, _ = built(target)
    head = item["source"].partition("table first:")[0]

    def emit(steps):
        _, document = probe.compile_case(
            tmp_path / str(steps), chained(head, steps, step), item["contract"]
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


# The guards of a MySQL project follow each table through every step above it.
FILTERED = """    from {p}
    group by id
    select id, v = sum(v)
    having sum(v) > 0
"""
UNITED = "    union all {p}, few\n"


@pytest.mark.parametrize(
    "step,status", ((FILTERED, "BLOCKED"), (UNITED, "VERIFIED")), ids=("deep", "wide")
)
def test_a_chain_of_sixty_steps_takes_mysql_about_as_long_as_postgresql(
    built, tmp_path, step, status
):
    """MySQL took 17 to 27 times as long, for a statement that nests too deep to be taken too."""
    spent = {}
    for target in ("postgres", "mysql"):
        item, _ = built(target)
        head = item["source"].partition("table first:")[0]
        few = "table few:\n    from rows\n    where 1 / id > 0\n    select id, v = id\n"
        program = chained(head + few, 60, step, "id")
        begun = time.process_time()
        _, document = probe.compile_case(tmp_path / target, program, item["contract"])
        spent[target] = time.process_time() - begun
    assert json.loads(document)["status"] == status
    # Windows counts this clock in steps of 1/64 s, and the emission takes a few of them.
    assert spent["mysql"] < 6 * max(1 / 16, spent["postgres"])


# Each table reads the one before twice, and its value two columns of these reads.
SUMMED = """    from {p}
    let o = {p}
    inner join o on o.id == {p}.id + {p}.v
    select id = {p}.id, v = o.v + {p}.v
"""


@pytest.mark.parametrize("mode", ("file", "project"))
def test_a_chain_that_doubles_its_tables_is_refused_before_it_is_walked(
    built, tmp_path, mode
):
    """MySQL joins at most 61 tables and stores a relation of more. With one outer JOIN in the
    statement the walk of its conditions took 7 s for these, twice that for each table more."""
    spent = {}
    for target in ("postgres", "mysql"):
        item, _ = built(target)
        head = item["source"].partition("table first:")[0]
        head = file_head(target) if mode == "file" else head
        chain = chained(head, 18, SUMMED, "id").replace("table result:", "table last:")
        chain += "query result:\n    from last\n    let r = rows\n"
        chain += "    left join r on r.id == last.v and r.id == last.id\n    select last.id\n"
        begun = time.process_time()
        if mode == "file":
            refusal = str(
                cli.emit_sql(tmp_path, chain, target, "--format", "json").json
            )
        else:
            _, document = probe.compile_case(tmp_path / target, chain, item["contract"])
            refusal = str(json.loads(document).get("blockers"))
        spent[target] = time.process_time() - begun
        limit = "relation_copy_limit_exceeded" if mode == "project" else "1024 times"
        assert (limit in refusal) == (target == "mysql"), refusal[:900]
    # Windows counts this clock in steps of 1/64 s, and the emission takes a few of them.
    assert spent["mysql"] < 6 * max(1 / 16, spent["postgres"])


@pytest.mark.parametrize(
    "mode,target,step,merged",
    (
        *product(("file", "project"), ("postgres", "mysql"), (DOUBLED,), (8,)),
        # Its SQL holds the text three times.
        *product(("file", "project"), ("postgres", "mysql"), (PADDED,), (4,)),
        ("file", "mysql", LOWERED, 2),
        ("file", "mysql", RAISED, 2),
        ("project", "mysql", RAISED, 3),
        ("file", "mysql", SWAPPED, 1),
        *product(("file", "project"), ("mysql",), (GUARDED.format("v * w"),), (4,)),
        *product(("file", "project"), ("mysql",), (GUARDED.format("v / w"),), (3,)),
        ("file", "mysql", GUARDED.format("v * w * w * w"), 2),
        ("file", "mysql", GUARDED.format("round(v * w)"), 2),
        ("file", "mysql", GUARDED.format("min(v * w, w)"), 3),
    ),
)
def test_a_chain_that_repeats_a_value_has_relations_kept_apart(
    built, tmp_path, target, step, merged, mode
):
    """The relation before the first that merges too much, and every so many after it."""
    item, _ = built(target)
    value = "ratio, w = ratio" if "id, w" in step else "text"

    def sql(steps):
        if mode == "file":
            program = chained(file_head(target), steps, step, value)
            run = cli.emit_sql(tmp_path, program, target, "--format", "json")
            assert run.codes == []
            return run.json["artifacts"][-1]["sql"]
        head = item["source"].partition("table first:")[0]
        _, document = probe.compile_case(
            tmp_path / str(steps), chained(head, steps, step, value), item["contract"]
        )
        return json.loads(document)["sql"]

    assert [kept(sql(steps)) for steps in (merged, merged + 1)] == [0, 1]
    long = sql(40)
    assert kept(long) == 39 // merged
    # PostgreSQL stores none that no filter reads.
    assert stored(long) == (0 if target == "postgres" else 39 // merged)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    "test,copy",
    (
        ("id != 0", "s0.id <> 0"),
        ("text is not None and 0 < id < 9", "s0.id < 9))"),
        # What a `let` computes stands in its place.
        ("nonzero", "s0.id <> 0"),
        ("several", "(((s0.id <> 0) AND (s0.id < 9)) OR (s0.id = 11))"),
        ("text is not None and both", "(s0.id <> 0) AND (s0.id < 9)"),
        ("lower(text) == 'x' and id in (1, 2)", "s0.id IN (1, 2))"),
        # A copy could fail, or would read another relation, for a row that the test before removes.
        ("100 / id > 2", None),
        ("v0 > 2", None),
        ("any(other.id == rows.id for other in rows)", None),
    ),
)
def test_a_relation_stored_for_its_size_has_the_tests_of_its_own_where(
    built, tmp_path, target, test, copy
):
    """Else the server computes `100 / id` for the rows that the `where` removes, and fails."""
    item, _ = built(target)
    head = item["source"].partition("table first:")[0]

    def first(steps):
        lets = "".join(f"    let v{n + 1} = v{n} + v{n}\n" for n in range(steps))
        query = (
            f"query result:\n    from rows\n    let v0 = 100 / id\n{lets}"
            "    let nonzero = id != 0\n    let both = nonzero and id < 9\n"
            "    let several = both or id == 11\n"
            f"    where {test} and v{steps} != 7\n"
            f"    select id, v = v{steps}\n"
        ).replace("'", '"')
        path = tmp_path / str(steps)
        document = json.loads(
            probe.compile_case(path, head + query, item["contract"])[1]
        )
        assert document["status"] == "VERIFIED"
        sql = re.sub(r"CAST\((\d+) AS [^)]*\)", r"\1", document["sql"])
        whole = re.sub(r"[`\"]", "", sql).replace("s0.order.", "s0.")
        # The first stage, and whether one is stored.
        return whole.partition(", p1 ")[0].partition(" WHERE ")[2], stored(sql)

    text, times = first(12)
    assert times > 0
    assert text == "" if copy is None else copy in text
    # The WHERE of a statement that stores nothing stands in its own place alone.
    assert first(2) == ("", 0)


def test_mysql_can_drop_a_copied_filter_to_fit_the_artifact_limit(built, tmp_path):
    """The filter has a copy in a stored relation, with no join tests to move."""
    item, _ = built("mysql")
    head = item["source"].partition("table first:")[0]
    lets = "".join(f"    let v{n + 1} = v{n} + v{n}\n" for n in range(12))
    source = (
        f"{head}query result:\n    from rows\n    let v0 = 100 / (id if id != 0 else 1)\n{lets}"
        "    where id < 9 and v12 != 7\n"
        "    select id, v = v12\n"
    )
    _, full = probe.compile_case(tmp_path / "full", source, item["contract"])
    sql = json.loads(full)["sql"]
    copy = " WHERE (`s0`.`order.id` < CAST(9 AS SIGNED))"
    assert stored(sql) and copy in sql and sql.count(" WHERE ") == 2

    contract = json.loads(item["contract"])
    limit = {"artifact_bytes": len(full) - 1}
    contract["environment"].append(
        {"scope": "statement", "key": "resource_limits", "value": limit}
    )
    _, limited = probe.compile_case(tmp_path / "limited", source, json.dumps(contract))
    document = json.loads(limited)
    assert document["status"] == "VERIFIED" and len(limited) < len(full)
    assert document["sql"] == sql.replace(copy, "", 1)


def test_postgres_estimates_a_stored_filter_once_before_an_anti_join(built, tmp_path):
    """Two estimates for the rare text can put the whole input inside a nested loop."""
    item, _ = built("postgres")
    head = item["source"].partition("table first:")[0]
    lets = "".join(f"    let v{n + 1} = v{n} + v{n}\n" for n in range(12))
    query = (
        f"table first:\n    from rows\n    let v0 = 100 / id\n{lets}"
        '    where text == "rare" and v12 != 7\n'
        "    select id, text, v = v12\n"
        "query result:\n    from first\n"
        "    where not any(o.text == first.text and o.id > first.id for o in rows)\n"
        "    select id, v\n"
    )
    _, document = probe.compile_case(tmp_path, head + query, item["contract"])
    result = json.loads(document)
    assert result["status"] == "VERIFIED"
    sql = result["sql"]
    assert stored(sql) > 0
    # The first projection also guards division with CASE and carries a kept column.
    guard, _, tests = sql.partition(" WHERE ")
    assert tests.count("'rare'") == 1
    assert tests.index("'rare'") < tests.index(" AS MATERIALIZED (")
    assert "CASE WHEN " in guard and "'rare'" in guard
    assert "<>" in tests.rpartition(" AS MATERIALIZED (")[2]
    assert "NOT EXISTS" in sql


def test_a_stored_relation_has_the_test_that_each_branch_of_an_or_holds(
    built, tmp_path
):
    """MySQL SQL has it beside the `or` over the JOIN, and the relation a copy of that."""
    item, _ = built("mysql")
    head = item["source"].partition("table first:")[0]
    lets = "".join(f"    let v{n + 1} = v{n} + v{n}\n" for n in range(12))
    query = (
        f"table first:\n    from rows\n    let v0 = 100 / id\n{lets}"
        "    let nonzero = id != 0\n    select id, nonzero, v = v12\n"
        "query result:\n    from first\n    let o = rows\n"
        "    left join o on first.id == o.id\n"
        "    where (first.nonzero and o.id > 3) or (first.nonzero and o.id is None)\n"
        "    select id = first.id, v = first.v\n"
    )
    _, document = probe.compile_case(tmp_path, head + query, item["contract"])
    document = json.loads(document)
    assert document["status"] == "VERIFIED"
    assert stored(document["sql"]) > 0
    first = document["sql"].replace("`", "").partition(", p1 ")[0]
    assert first.endswith("s0.order.id <> CAST(0 AS SIGNED)))")


# What reads a chain once for each row of `rows` on PostgreSQL, but the last, a semi JOIN.
NEXT = "any(r.id == rows.id and r.v > rows.text for r in {last})"
PER_ROW = {
    "item": f"    from rows\n    select id, z = {NEXT}\n",
    "or": f"    from rows\n    where {NEXT} or id < 10\n    select id\n",
    "where": f"    from rows\n    where {NEXT}\n    select id\n",
}
PROJECT_PER_ROW = {
    "scalar": "    let least:\n        capture rows\n        from {last}\n        where {last}.id == rows.id\n"
    "        select v\n        order by v\n        limit 1\n"
    "    from rows\n    select id, z = scalar least.v\n",
    "exists": "    let some:\n        capture rows\n        from {last}\n"
    "        where {last}.id == rows.id and {last}.v > rows.text\n        select id\n"
    "    from rows\n    where exists some\n    select id\n",
    "lateral": "    let least:\n        capture rows\n        from {last}\n"
    "        where {last}.id == rows.id and {last}.v > rows.text\n        select v, id\n"
    "        order by v, id\n        limit 1\n"
    "    from rows\n    left join least on True\n    select id = rows.id, z = least.v\n",
}


def over_a_chain(
    built,
    tmp_path,
    mode,
    query,
    steps,
    step=DOUBLED,
    value="text",
    collation="C",
    storage=None,
    target="postgres",
):
    """The statement of a relation over the last of so many steps."""

    def text(head):
        body = chained(head, steps, step, value).replace(
            "table result:", f"table t{steps}:"
        )
        # A read of `t0` would be the second one of it, after the chain's.
        others = f"table others:\n    from rows\n    select id, v = {value}\n"
        if "(late," in query:
            others += 'late: Timestamp = "2024-01-31 00:00:00"\n'
        return f"{body}{others}table result:\n{query}"

    if mode == "file":
        program = text(file_head(target))
        run = cli.emit_sql(tmp_path, program, target, "--format", "json")
        assert run.codes == []
        return run.json["artifacts"][-1]["sql"]
    item, _ = built(target)
    head = item["source"].partition("table first:")[0]
    contract = item["contract"].replace('"C"', f'"{collation}"')
    if storage:
        assert storage[0] in contract
        contract = contract.replace(*storage)
    _, document = probe.compile_case(tmp_path, text(head), contract)
    document = json.loads(document)
    assert document["status"] == "VERIFIED"
    return document["sql"]


@pytest.mark.parametrize(
    "mode,shape,steps,stores",
    (
        *(
            (mode, shape, steps, steps == 12)
            for mode in ("file", "project")
            for shape in ("item", "or")
            for steps in (11, 12)
        ),
        *((mode, "where", 9, True) for mode in ("file", "project")),
        *(
            ("project", shape, steps, steps == 12)
            for shape in ("exists", "lateral")
            for steps in (11, 12)
        ),
        # No filter reads the value.
        ("project", "scalar", 40, False),
    ),
)
def test_postgres_stores_no_chain_that_it_would_scan_for_each_row(
    built, tmp_path, mode, shape, steps, stores
):
    """Up to 5,000 nodes the filter of each row goes below the chain, which can use an index."""
    query = {**PER_ROW, **PROJECT_PER_ROW}[shape].format(last=f"t{steps}")
    sql = over_a_chain(built, tmp_path, mode, query, steps)
    assert (stored(sql), sql.count(APART)) == (int(stores), (steps - 1) // 8)


@pytest.mark.parametrize("mode", ("file", "project"))
@pytest.mark.parametrize(
    "test,picks",
    (
        ("r.v == rows.text", False),
        ("r.id > rows.id", False),
        ("(r.id < rows.id or r.id > rows.id + 5)", False),
        ("r.id not in (rows.id, 5)", False),
        ("r.id in (rows.id, 5)", True),
        ("rows.id <= r.id <= rows.id + 5", True),
        ("r.id > rows.id and r.id < rows.id + 5", True),
    ),
)
def test_postgres_stores_a_chain_that_each_row_reads_as_a_whole(
    built, tmp_path, mode, test, picks
):
    """Where no index can pick the rows, the chain that is read is stored, and so computed once and
    not for each row. A project leaves out the repeated `v` where nothing reads it, and then
    nothing repeats."""
    read = f"any({test} and r.id != 7 for r in t17)"
    query = f"    from rows\n    select id, z = {read}\n"
    sql = over_a_chain(built, tmp_path, mode, query, 17)
    kept = (0, 2) if picks else (1, 2)
    repeats = mode == "file" or "v" in test
    assert (stored(sql), sql.count(APART)) == (kept if repeats else (0, 0))


# A project names the collation "C" at the literal of a `coalesce`, and an index serves only its own.
@pytest.mark.parametrize(
    "mode,collation", (("file", "C"), ("project", "C"), ("project", "en_US.utf8"))
)
@pytest.mark.parametrize(
    "test,picks",
    (
        ("r.k == rows.text", True),
        ('r.k == coalesce(rows.text, "x")', "C"),
        ('r.k in (rows.text, "x")', True),
        # A constant can pick few rows, but a project stores the chain for a Text.
        ("r.id == 5", True),
        ('r.k == "x"', "file"),
        # The value is an Int, though its SQL names the type of a Text.
        ('r.id == len("x")', "C"),
        ("r.id == year(add_months(late, 1))", True),
        ('(r.k == "x" or r.k == rows.text)', "file"),
        ("(r.id in (rows.id, 5) or r.id in (rows.id, 6))", True),
        ("(r.id in (rows.id, 5) or r.id > rows.id)", False),
        ("(r.id == rows.id or r.id > rows.id)", False),
        # An OR that is the whole filter.
        ("r.id in (rows.id, 5) or r.id > rows.id", False),
        ("r.id == rows.id or r.id > rows.id", False),
        ("rows.id <= r.id <= rows.id + 5 or r.id > rows.id", False),
        ("r.id in (rows.id, 5) or r.id in (rows.id, 6)", True),
        ("(r.id == rows.id or r.id == 5)", True),
        ("not (r.id == rows.id)", False),
        ("any(s.id == r.id for s in others)", False),
        # Only an equality with the same column of `s` goes below a relation kept apart.
        ("any(s.id == r.id and s.k == rows.text for s in others)", False),
        ("any(s.id == r.id and s.id == rows.id for s in others)", True),
        # Most rows can have NULL, so it counts only beside another test.
        ("r.k is None", False),
        ("(r.id == rows.id or r.k is None)", True),
        # Constants pick the same rows for each row, often many.
        ('r.k in ("x", "y")', False),
        ('rows.text <= r.k <= "x"', False),
        ("r.id in (5, 6)", False),
        ("1 <= r.id <= 5", False),
        ("r.id > rows.id and r.id < 5", False),
    ),
)
def test_postgres_stores_a_chain_whose_rows_no_index_picks_for_each_row(
    built, tmp_path, mode, collation, test, picks
):
    query = f"    from rows\n    select id, z = any({test} and r.v > rows.text for r in t10)\n"
    sql = over_a_chain(
        built, tmp_path, mode, query, 10, KEYED, "text, k = text", collation
    )
    picked = picks in (True, mode, collation)
    assert (stored(sql), sql.count(APART)) == (0 if picked else 1, 1)


@pytest.mark.parametrize("other,stores", (("rhs", 0), ("lhs", 1)))
def test_postgres_asks_for_the_collations_of_the_tables_that_a_statement_reads(
    tmp_path, other, stores
):
    """The contract also binds `rhs`, which the statement does not read."""
    test = 'r.k == coalesce(lhs.label, "x") and r.v > lhs.label'
    body = chained("", 10, KEYED, "label, k = label").replace("from rows", "from lhs")
    body = body.replace("table result:", "table t10:")
    body += (
        f"table result:\n    from lhs\n    select id, z = any({test} for r in t10)\n"
    )
    item = probe.labelled_join_witness("postgres", body)
    contract = json.loads(item["contract"])
    for source in contract["sources"]:
        if source["selector"]["name"] == other:
            domain = source["fields"][2]["representation"]["domain"]
            domain["collation"] = "en_US.utf8"
    _, data = probe.compile_case(tmp_path, item["source"], json.dumps(contract))
    document = json.loads(data)
    assert document["status"] == "VERIFIED", document["blockers"]
    assert stored(document["sql"]) == stores


@pytest.mark.parametrize("mode", ("file", "project"))
@pytest.mark.parametrize(
    "test,picks",
    (
        ("s.id > rows.id and any(r.id == rows.id and HOT)", True),
        ("s.id == rows.id and any(r.id == s.id and HOT)", True),
        ("s.id == rows.id and not any(r.id == s.id and HOT)", True),
        ("s.v == rows.text and any(r.id == s.id and HOT)", False),
        ("s.id > rows.id and any(r.id == s.id and HOT)", False),
    ),
)
def test_postgres_keeps_a_chain_apart_in_a_read_inside_another_only_by_its_own_test(
    built, tmp_path, mode, test, picks
):
    test = test.replace("HOT", "r.v > rows.text for r in t10")
    query = f"    from rows\n    select id, z = any({test} for s in others)\n"
    sql = over_a_chain(built, tmp_path, mode, query, 10)
    assert (stored(sql), sql.count(APART)) == (0 if picks else 1, 1)


@pytest.mark.parametrize("mode", ("file", "project"))
@pytest.mark.parametrize(
    "test,picks",
    (
        ("s.id > rows.id and any(r.id == s.id and r.v > rows.text for r in t10)", True),
        (
            "s.id > rows.id and not any(r.id == s.id and r.v > rows.text for r in t10)",
            True,
        ),
        ("s.id > rows.id and any(r.id == s.id and r.v > s.v for r in t10)", False),
    ),
)
def test_postgres_runs_an_any_inside_a_where_any_for_each_pair_of_rows(
    built, tmp_path, mode, test, picks
):
    """It joins the outer one, but no inner one that reads both sides of that JOIN."""
    query = f"    from rows\n    where any({test} for s in others)\n    select id\n"
    sql = over_a_chain(built, tmp_path, mode, query, 10)
    assert (stored(sql), sql.count(APART)) == (0 if picks else 1, 1)


@pytest.mark.parametrize("mode", ("file", "project"))
@pytest.mark.parametrize(
    "test,stores",
    (
        ("any(not (r.id == rows.id) and HOT)", 2),
        ("any(r.id == rows.id and HOT)", 2),
        # By a key of another relation in the read MySQL finds the rows of the step below.
        ("any(s.id > rows.id and any(r.id == s.id and HOT) for s in others)", 1),
        ("any(s.id + 1 == rows.id and any(r.id == s.id and HOT) for s in others)", 1),
        ("any(KEY and r.v > rows.text for r in t10)", 1),
        ("any(s.id == rows.id and any(r.id == s.id and HOT) for s in others)", 2),
        ("any(s.id > rows.id and any(r.v == s.v and HOT) for s in others)", 2),
        ("any(s.id > rows.id and any(r.id + 0 == s.id and HOT) for s in others)", 2),
    ),
)
def test_mysql_stores_the_step_too_that_each_row_reads_but_not_where_a_key_joins_it(
    built, tmp_path, mode, test, stores
):
    """Without it MySQL computes the steps above the stored one for each pair of rows."""
    test = test.replace("HOT", "r.v > rows.text for r in t10")
    test = test.replace("KEY", "any(s.id == r.id and s.v > rows.text for s in others)")
    query = f"    from rows\n    select id, z = {test}\n"
    sql = over_a_chain(built, tmp_path, mode, query, 10, target="mysql")
    assert stored(sql) == stores


# `first` is what the first table selects beside `id`.
@pytest.mark.parametrize("mode", ("file", "project"))
@pytest.mark.parametrize(
    "first,test,picks",
    (
        ("text, k = text", "r.k == rows.text", True),
        ("text, k = text\n    order by id\n    limit 9", "r.id == rows.id", False),
        ("text, k = text\n    order by id\n    limit 9", "r.k == rows.text", False),
        (
            "text, k = row_number() window(order by id)",
            "r.id == rows.id and r.k > 5",
            False,
        ),
        (
            "text, k = row_number() window(partition by id order by text)",
            "r.id == rows.id and r.k > 5",
            True,
        ),
    ),
)
def test_postgres_stores_a_chain_of_which_no_index_has_the_column(
    built, tmp_path, mode, first, test, picks
):
    query = f"    from rows\n    select id, z = any({test} and r.v > rows.text for r in t10)\n"
    sql = over_a_chain(built, tmp_path, mode, query, 10, KEYED, first)
    assert (stored(sql), sql.count(APART)) == (0 if picks else 1, 1)


@pytest.mark.parametrize("mode", ("file", "project"))
def test_postgres_stores_a_chain_over_a_step_that_the_statement_reads_twice(
    built, tmp_path, mode
):
    """PostgreSQL stores such a step by itself, and an index has none of its columns."""
    read = "any(r.id == rows.id and r.v > rows.text for r in t10)"
    twice = f"any(s.id == rows.id for s in t0), z = {read}"
    for outputs, kept in ((f"z = {read}", (0, 1)), (f"y = {twice}", (1, 1))):
        query = f"    from rows\n    select id, {outputs}\n"
        sql = over_a_chain(built, tmp_path, mode, query, 10)
        assert (stored(sql), sql.count(APART)) == kept


UNITED = """table one:
    from rows
    select id, k = text, v = text
table two:
    from rows
    select {id}, k = text, v = text
table both:
    union all one, two
"""
PAIRED = """table both:
    from rows
    let other = rows
    {side} join other on other.id == rows.id
    select id = rows.id, k = rows.text, j = other.text, m = other.id, v = rows.text
"""


@pytest.mark.parametrize(
    "first,test,picks",
    (
        (UNITED.format(id="id"), "r.id == rows.id", True),
        (UNITED.format(id="id"), "r.id in (rows.id, 5)", True),
        (UNITED.format(id="id = id + 0"), "r.id == rows.id", False),
        # No index serves an OR over the columns of two tables, nor a test of NULL that stays
        # above an outer join.
        (PAIRED.format(side="inner"), "(r.id == rows.id or r.k is None)", True),
        (PAIRED.format(side="inner"), "(r.m == rows.id or r.j is None)", True),
        (PAIRED.format(side="inner"), "(r.id == rows.id or r.j is None)", False),
        (PAIRED.format(side="inner"), "(r.id == rows.id or r.j == rows.text)", False),
        (PAIRED.format(side="left"), "(r.m == rows.id or r.j is None)", False),
        (PAIRED.format(side="left"), "r.m == rows.id", True),
    ),
)
def test_postgres_reads_a_chain_over_two_inputs_by_the_index_of_each(
    built, tmp_path, first, test, picks
):
    kept = "k, j, m, v" if "j = " in first else "k, v"
    names = ("both", *(f"t{n}" for n in range(1, 11)))
    steps = "".join(
        f"table {name}:\n{DOUBLED.format(p=before).replace('v =', f'{kept} =')}"
        for before, name in pairwise(names)
    )
    item, _ = built("postgres")
    source = f"""{item["source"].partition("table first:")[0]}{first}{steps}table result:
    from rows
    select id, z = any({test} and r.v > rows.text for r in t10)
"""
    _, document = probe.compile_case(tmp_path, source, item["contract"])
    document = json.loads(document)
    assert document["status"] == "VERIFIED"
    sql = document["sql"]
    assert (stored(sql), sql.count(APART)) == (0 if picks else 1, 1)


@pytest.mark.parametrize("test", ("r.k == rows.text", 'r.k in (rows.text, "x")'))
def test_postgres_stores_a_chain_whose_char_column_is_read_through_a_cast(
    built, tmp_path, test
):
    query = f"    from rows\n    select id, z = any({test} and r.v > rows.text for r in t10)\n"
    char = ('"kind":"pg_text"', '"kind":"pg_char","length":64')
    for storage, kept in ((None, (0, 1)), (char, (1, 1))):
        sql = over_a_chain(
            built, tmp_path, "project", query, 10, KEYED, "text, k = text", "C", storage
        )
        assert (stored(sql), sql.count(APART)) == kept


def test_postgres_keeps_a_chain_apart_whose_filter_reads_another_relation(
    built, tmp_path
):
    """The filter alone passes the bound again over the relation that is kept apart."""
    chain = chained("", 9, DOUBLED).replace("table result:", "table t9:")
    before, step, last = chain.rpartition("    from t8\n")
    few = "    let few:\n        from rows\n        select id\n"
    query = (
        f"table result:\n    from rows\n    select id, z = {NEXT.format(last='t9')}\n"
    )
    item, _ = built("postgres")
    head = item["source"].partition("table first:")[0]
    text = f'{head}{before}{few}{step}    where id in few or v > "x"\n{last}{query}'
    _, document = probe.compile_case(tmp_path, text, item["contract"])
    document = json.loads(document)
    assert (document["status"], document.get("blockers", [])) == ("VERIFIED", [])
    assert (stored(document["sql"]), document["sql"].count(APART)) == (0, 1)


# Relations over rows picked by an order, or with an output computed from a parameter.
@pytest.mark.parametrize("above", ("limit", "row_number", "parameter"))
@pytest.mark.parametrize("steps", range(2, 9))
def test_mysql_reads_twice_a_stored_chain_over_picked_rows_or_a_parameter(
    built, tmp_path, above, steps
):
    value = "v * v if id > least else v" if above == "parameter" else "v * v"
    first = {
        "limit": "select id, v = ratio\norder by id\nlimit 500\n",
        "row_number": "select:\n    id\n    v = ratio\n    r = row_number() window(order by id)\n",
        "parameter": "select id, v = ratio\n",
    }
    bodies = [f"from rows\n{first[above]}"]
    bodies += [f"from c{n}\nselect id, v = {value}\n" for n in range(steps)]
    lets = "".join(
        f"    let c{n}:\n" + "".join(f"        {line}\n" for line in body.splitlines())
        for n, body in enumerate(bodies)
    )
    item, _ = built("mysql")
    head = item["source"].partition("table first:")[0]
    signature = "result(least: Int)" if above == "parameter" else "result"
    last = f"c{steps}"
    query = (
        f"query {signature}:\n{lets}    let o = {last}\n    from {last}\n"
        f"    inner join o on o.id == {last}.id\n    select id = {last}.id, v = {last}.v, w = o.v\n"
    )
    contract = json.loads(item["contract"])
    if above == "parameter":
        contract["environment"].append(
            {
                "key": "parameter_protocol",
                "scope": "statement",
                "value": "mysql_prepared",
            }
        )
    _, document = probe.compile_case(tmp_path, head + query, json.dumps(contract))
    document = json.loads(document)
    assert (document["status"], document.get("blockers", [])) == ("VERIFIED", [])
    assert (stored(document["sql"]) > 1) == (steps > 2)


@pytest.mark.parametrize("mode", ("file", "project"))
@pytest.mark.parametrize("reads", (2, 3))
def test_mysql_stores_a_chain_once_that_a_statement_reads_often(
    built, tmp_path, mode, reads
):
    """The reads of a stored relation share its rows, by a SELECT of all of them."""
    steps = 18
    last = f"t{steps}"
    joins = "".join(f"    inner join {n} on rows.id == {n}.id\n" for n in "lmn"[:reads])
    lets = "".join(f"    let {n} = {last}\n" for n in "lmn"[:reads])
    query = f"table result:\n    from rows\n{lets}{joins}    select id = rows.id, v = l.v, w = m.v\n"
    item, _ = built("mysql")

    def text(head):
        body = chained(head, steps, DOUBLED)
        return body.replace("table result:", f"table {last}:") + query

    if mode == "file":
        program = text(file_head("mysql"))
        run = cli.emit_sql(tmp_path, program, "mysql", "--format", "json")
        assert run.codes == []
        sql = run.json["artifacts"][-1]["sql"]
    else:
        head = item["source"].partition("table first:")[0]
        _, document = probe.compile_case(tmp_path, text(head), item["contract"])
        sql = json.loads(document)["sql"]
    # The relation above the last stored one, which MySQL merges into each read, reads it so.
    assert stored(sql) == steps // 8 + 1


def test_mysql_reads_a_chain_over_a_limit_four_times(tmp_path):
    """Each of two reads of `pairs` reads `wide` twice, which stands on a limit."""
    chain = chained(file_head("mysql"), 7, DOUBLED)
    chain = chain.replace("v = text\n", "v = text\n    order by id\n    limit 50\n")
    program = f"""{chain}table wide:
    from result
    let other = rows
    left join other on other.id == result.id
    select id = result.id, v = coalesce(result.v, result.v)
table pairs:
    from wide
    let other = wide
    inner join other on other.id == wide.id
    select id = wide.id, v = coalesce(wide.v, wide.v)
query twice:
    from rows
    let l = pairs
    left join l on l.id == rows.id
    let r = pairs
    left join r on r.id == rows.id
    select id = rows.id, v = l.v, w = r.v
"""
    run = cli.emit_sql(tmp_path, program, "mysql", "--format", "json")
    assert run.codes == []


@pytest.mark.parametrize("reads", (1, 2, 3))
def test_mysql_stores_no_copies_of_a_bound_value(built, tmp_path, reads):
    """A bound value stands once in the SQL, so a relation that computes one and that a
    statement reads three times is not the one that MySQL stores."""
    item, _ = built("mysql")
    steps = 9
    names = "lmn"[:reads]
    lets = "".join(
        f"    let c{n}:\n        from {'rows' if n == 0 else f'c{n - 1}'}\n        select id, v = "
        + ("text\n" if n == 0 else "coalesce(v, v, other)\n")
        for n in range(steps + 1)
    )
    joins = "".join(
        f"    let {n} = c{steps}\n    inner join {n} on rows.id == {n}.id\n"
        for n in names
    )
    shown = ", ".join(f"{n}_v = {n}.v" for n in names)
    head = item["source"].partition("table first:")[0]
    query = f"query result(other: Text):\n{lets}    from rows\n{joins}    select id = rows.id, {shown}\n"
    contract = json.loads(item["contract"])
    contract["environment"].append(
        {"key": "parameter_protocol", "scope": "statement", "value": "mysql_prepared"}
    )
    _, document = probe.compile_case(tmp_path, head + query, json.dumps(contract))
    document = json.loads(document)
    assert document["status"] == "VERIFIED"
    assert (stored(document["sql"]) > 0, document["sql"].count("?")) == (True, steps)


@pytest.mark.parametrize(
    "target,form,value",
    (
        ("postgres", BETWEEN, "text"),
        ("mysql", NULLIF, "text"),
        ("mysql", "nullif({} * ratio, 2.5)", "ratio"),
    ),
)
def test_one_expression_past_the_limit_of_nodes_is_refused(
    built, tmp_path, target, form, value
):
    """Its server copies the operand in it, and no relation stands between the copies."""
    guarded = value == "ratio"
    for _ in range(17):
        value = form.format(f"({value})")
    query = f"query result:\n    from rows\n    select id, v = {value}\n"
    run = cli.emit_sql(tmp_path, file_head(target) + query, target, "--format", "json")
    assert run.codes == ["PIE-B1000"]
    message = run.json["diagnostics"][0]["message"]
    assert "more than 100000 expression nodes in one SELECT" in message
    # Only SQL that holds the guard of a Float operation speaks of it.
    assert ("a Float `*` or `/`" in message) == guarded
    item, _ = built(target)
    head = item["source"].partition("table first:")[0]
    _, document = probe.compile_case(tmp_path / "p", head + query, item["contract"])
    (blocker,) = json.loads(document)["blockers"]
    assert (blocker["code"], blocker["subject"]["detail"]) == (
        "PIE-B1007",
        "merged_expression_limit_exceeded",
    )
    assert ("a Float `*` or `/`" in blocker["suggestion"]) == (target == "mysql")


# Runs the command with at most 3 GiB of address space.
_BOUNDED = """import resource, sys
resource.setrlimit(resource.RLIMIT_AS, (3 << 30, 3 << 30))
from pietto import cli
sys.exit(cli.main(sys.argv[1:]))
"""


@pytest.mark.skipif(sys.platform != "linux", reason="macOS does not hold RLIMIT_AS")
@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_where_test_that_lets_repeat_is_traced_once_for_each_let(
    built, tmp_path, target
):
    """The order of `flag` asks whether the WHERE tests it. Each `let` reads the one before
    it twice, so a trace that follows every read holds 2^40 of them and ends the process."""
    item, _ = built(target)
    head = item["source"].partition("table first:")[0]

    def query(lets):
        steps = "".join(f"    let ok{n + 1} = ok{n} and ok{n}\n" for n in range(lets))
        return (
            f"{head}query result:\n    from rows\n    let ok0 = flag is not None\n{steps}"
            f"    where ok{lets}\n    select id\n    order by flag{direction}\n"
        )

    direction, placed = {
        "postgres": (" desc", "NULLS LAST"),
        "mysql": ("", "IS NULL,"),
    }[target]
    _, document = probe.compile_case(tmp_path / "few", query(3), item["contract"])
    few = json.loads(document)
    assert few["status"] == "VERIFIED"
    assert "ORDER BY" in few["sql"] and placed not in few["sql"]

    root = tmp_path / "many"
    probe.write_case(root, query(40))
    (root / "contract.json").write_text(item["contract"], encoding="utf-8")
    command = ["emit-sql", "--project", str(root), "--module", "main.pietto"]
    command += ["--kind", "query", "--name", "result", "--dialect", target]
    command += ["--emission-contract", "contract.json", "--format", "json"]
    done = subprocess.run(
        [sys.executable, "-c", _BOUNDED, *command], capture_output=True, text=True
    )
    assert done.returncode == 0, done.stderr
    assert kept(json.loads(done.stdout)["sql"]) > 1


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

    def stores(steps, where):
        _, document = probe.compile_case(
            tmp_path / f"{steps}-{where}", united(head, steps, where), item["contract"]
        )
        return kept(json.loads(document)["sql"])

    # The server writes the filter into each of the twelve SELECTs.
    assert [stores(4, True), stores(5, True), stores(5, False)] == [0, 1, 0]


# Steps that double `v`, then what reads the last of them. Each step reads the windows of the one
# before: project mode leaves out a window that nothing reads.
WINDOWED = """    from {p}
    let w = coalesce(v, v + r + s)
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
    "windows": (
        WINDOWED,
        "    from {last}\n    where v > 0\n    select id, v, r, s\n",
        "id, r = id, s = id",
    ),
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
    item, _ = built(target)
    project_head = item["source"].partition("table first:")[0]

    def text(head):
        body = chained(head, steps, step, value)
        return body.replace("table result:", f"table t{steps}:") + (
            "table result:\n" + last.format(last=f"t{steps}")
        )

    run = cli.emit_sql(tmp_path, text(file_head(target)), target, "--format", "json")
    assert run.codes == []
    _, document = probe.compile_case(
        tmp_path / "project", text(project_head), item["contract"]
    )
    for sql in (run.json["artifacts"][-1]["sql"], json.loads(document)["sql"]):
        assert kept(sql) == 0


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
    item, _ = built(target)
    project_head = item["source"].partition("table first:")[0]

    def text(head):
        # MySQL sends no filter below a Text key, which it groups by another value.
        body = chained(head, steps, GROUPED, "id")
        return body.replace("table result:", f"table {last}:") + query

    run = cli.emit_sql(tmp_path, text(file_head(target)), target, "--format", "json")
    assert run.codes == []
    _, document = probe.compile_case(
        tmp_path / "project", text(project_head), item["contract"]
    )
    for sql in (run.json["artifacts"][-1]["sql"], json.loads(document)["sql"]):
        assert stored(sql) > 0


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
    id_key = unique(id)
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
    assert run.codes == []
    assert (kept(run.json["artifacts"][-1]["sql"]) == 0) == (target in kept_on)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_an_order_by_expression_of_an_output_name_reads_its_value_again(
    tmp_path, target
):
    def stores(order, value="id"):
        # 511 nodes, which an ORDER BY of the name does not compute again.
        body = chained(file_head(target), 8, DOUBLED, value)
        body = body.replace("table result:", "table t8:")
        query = f"table result:\n    from t8\n    select id, v\n    order by {order}\n"
        run = cli.emit_sql(tmp_path, body + query, target, "--format", "json")
        return kept(run.json["artifacts"][-1]["sql"])

    # MySQL sorts None last under DESC by itself; under ASC it tests the value once more.
    assert stores("v, id" if target == "postgres" else "v desc, id") == 0
    assert stores("v is None, id") == 1
    # MySQL sorts a Text by its COLLATE, an expression that reads the value again.
    again = 1 if target == "mysql" else 0
    assert stores("v desc, id" if target == "mysql" else "v, id", "text") == again


# What a query over `rows` reads, and the columns of the source that its SQL names.
A_STEP = """table step:
    from rows
    select id, text, ratio, inverse = 1.0 / ratio
"""
READ_COLUMNS = {
    # The test and the output of later steps; `text` and `inverse` go.
    "output": (
        A_STEP + "query result:\n    from step\n    where ratio > 0.0\n    select id\n",
        {"id", "ratio"},
    ),
    "order": (
        A_STEP + "query result:\n    from step\n    select id\n    order by text, id\n",
        {"id", "text"},
    ),
    # A JOIN carried each column of both sources through every later step.
    "join": (
        A_STEP
        + "table pairs:\n    from step\n    inner join rows on step.id == rows.id\n"
        "    select id = step.id, text = step.text, money = rows.money\n"
        "query result:\n    from pairs\n    select id, money\n",
        {"id", "money"},
    ),
    # Rows alone: the first column that is never None.
    "count": (
        A_STEP + "query result:\n    from step\n    select n = count()\n",
        {"id"},
    ),
    # Each column counts for the rows of these.
    "distinct": (
        "table step:\n    from rows\n    select distinct text, ratio\n"
        "query result:\n    from step\n    select n = count()\n",
        {"text", "ratio"},
    ),
    "union": (
        A_STEP + "table both:\n    union all:\n        from step\n        from step\n"
        "query result:\n    from both\n    select n = count()\n",
        {"id", "text", "ratio"},
    ),
}


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("shape", sorted(READ_COLUMNS))
def test_a_project_statement_names_only_the_source_columns_that_something_reads(
    built, tmp_path, target, shape
):
    query, columns = READ_COLUMNS[shape]
    item, _ = built(target)
    head = item["source"].partition("table first:")[0]
    _, document = probe.compile_case(tmp_path, head + query, item["contract"])
    sql = json.loads(document)["sql"]
    quote = '"' if target == "postgres" else "`"
    fields = json.loads(item["contract"])["sources"][0]["fields"]
    named = {
        field["name"]
        for field in fields
        if quote + field["column"].replace(quote, quote * 2) + quote in sql
    }
    assert named == columns, sql
    # The division fails for no row where nothing reads it.
    assert (" / " in sql) == (shape == "union"), sql


# Rows that a JOIN or a test drops, a value that can fail for them, and a column beside it that
# nothing reads but that keeps the server from merging the stage into its reader.
A_JOIN = """table step:
    from rows
    let other = rows
    inner join other on rows.id == other.id
    select id = rows.id, ratio = rows.ratio
"""
A_TEST = "table step:\n    from rows\n    where ratio > 0.0\n    select id, ratio\n"
NO_TEST = "table step:\n    from rows\n    select id, ratio\n"
A_SET = """table ones:
    from rows
    select id, ratio
table others:
    from rows
    select id = id + 1, ratio
table step:
    {} distinct:
        from ones
        from others
"""
ROW_NUMBER = "row_number() window(order by id)"
BY_VALUE = "query result:\n    from shares\n    where share > 0.5\n    select id\n"
# The server computes `nearest` for a row of `shares`, by a value of that row.
BY_ROW = """query result:
    let nearest:
        capture shares
        from rows
        where rows.id == shares.id
        select id = rows.id, inverse = 1.0 / {}
        order by id
        limit 1
    from shares
"""
BY_SCALAR = "    where scalar nearest.inverse > 0.5\n    select id\n"
# These take nothing from the row of `shares`, but the server computes them for it.
OF_ANOTHER = """query result:
    let lowest:
        from rows
        select id, inverse = 1.0 / ratio
        order by id
        limit 1
    from shares
    where id > 3 or ratio >= scalar lowest.inverse
    select id
"""
IN_ANOTHER = """table inverses:
    from rows
    select inverse = 1.0 / ratio
query result:
    from shares
    where ratio in inverses
    select id
"""
BY_JOINED = """table inverses:
    from rows
    select id, inverse = 1.0 / ratio
query result:
    from shares
    inner join inverses on shares.id == inverses.id
    where shares.ratio > 0.5 or inverses.inverse > 0.5
    select id = shares.id
"""
KEPT_APART = {
    "window": (A_JOIN, ROW_NUMBER, BY_VALUE, ("postgres", "mysql")),
    "window_over_a_test": (A_TEST, ROW_NUMBER, BY_VALUE, ("postgres", "mysql")),
    # PostgreSQL takes a test into both sides of an INTERSECT, and into neither of an EXCEPT.
    "window_over_an_intersect": (
        A_SET.format("intersect"),
        ROW_NUMBER,
        BY_VALUE,
        ("postgres",),
    ),
    "window_over_an_except": (A_SET.format("except"), ROW_NUMBER, BY_VALUE, ()),
    "order": (
        A_JOIN,
        ROW_NUMBER,
        "query result:\n    from shares\n    select id\n    order by share, id\n",
        ("postgres", "mysql"),
    ),
    # The value is computed in the reader's reader, and the JOIN reads it.
    "later": (
        A_JOIN,
        ROW_NUMBER,
        "table halves:\n    from shares\n    select id, half = 0.5 / ratio\n"
        "query result:\n    from rows\n    inner join halves on rows.ratio == halves.half\n"
        "    select id = rows.id\n",
        ("postgres", "mysql"),
    ),
    # PostgreSQL computes a value of the NULL-extended relation below the outer JOIN.
    "outer_join": (
        A_JOIN,
        ROW_NUMBER,
        "query result:\n    from rows\n    left join shares on rows.id == shares.id\n"
        "    select id = rows.id, share = coalesce(shares.share, 0.0)\n",
        ("postgres",),
    ),
    # The value is computed below the window, and tested above it.
    "earlier": (
        A_JOIN.replace("step:", "raw:").replace(
            "ratio = rows.ratio", "ratio = 2.0 / rows.ratio"
        )
        + "table step:\n    from raw\n    select id, ratio\n",
        ROW_NUMBER,
        "query result:\n    from shares\n    where ratio > 0.5\n    select id\n",
        ("postgres", "mysql"),
    ),
    # It stands below the JOIN too, which its test would pass.
    "below_the_join": (
        "table raw:\n    from rows\n    select id, ratio = 2.0 / ratio\n"
        "table step:\n    from raw\n    inner join rows on raw.id == rows.id\n"
        "    select id = raw.id, ratio = raw.ratio\n",
        ROW_NUMBER,
        "query result:\n    from shares\n    where ratio > 0.5\n    select id\n",
        ("postgres", "mysql"),
    ),
    # A server takes no JOIN's test below a window, also by the key that it partitions by.
    "partitions": (
        A_JOIN,
        "rank() window(partition by ratio order by id)",
        "query result:\n    from rows\n    inner join shares on rows.ratio == shares.share\n"
        "    select id = rows.id\n",
        ("postgres", "mysql"),
    ),
    "subquery": (A_JOIN, "id in ids", BY_VALUE, ("mysql",)),
    # PostgreSQL stores `step` for its two reads.
    "second_read": (A_JOIN, "id in seen", BY_VALUE, ("postgres", "mysql")),
    "scalar": (
        A_JOIN,
        ROW_NUMBER,
        BY_ROW.format("shares.ratio") + BY_SCALAR,
        ("postgres", "mysql"),
    ),
    # The value is not one of `shares`, but the row of `shares` chooses it.
    "scalar_over_a_test": (
        A_TEST,
        ROW_NUMBER,
        BY_ROW.format("rows.ratio") + BY_SCALAR,
        ("postgres", "mysql"),
    ),
    "scalar_of_a_stage": (
        A_JOIN,
        ROW_NUMBER,
        BY_ROW.format("rows.ratio").replace("query result:", "table near:")
        + "    select id, inverse = scalar nearest.inverse\n"
        "query result:\n    from near\n    select id\n    order by inverse, id\n",
        ("postgres", "mysql"),
    ),
    "any": (
        A_JOIN,
        ROW_NUMBER,
        "query result:\n    from shares\n"
        "    where any(r.id == shares.id and 1.0 / r.ratio > 0.5 for r in rows)\n    select id\n",
        ("postgres", "mysql"),
    ),
    # The server adds up the ids of the one ratio that the row asks for.
    "any_of_a_total": (
        A_JOIN,
        ROW_NUMBER,
        "table totals:\n    from rows\n    group by ratio\n    select ratio, total = sum(id)\n"
        "query result:\n    from shares\n"
        "    where any(t.ratio == shares.ratio and t.total > 3 for t in totals)\n"
        "    select id\n",
        ("postgres", "mysql"),
    ),
    # The server can compute it before the JOIN of `step`.
    "lateral": (
        A_JOIN,
        ROW_NUMBER,
        BY_ROW.format("shares.ratio") + "    let near = nearest\n    cross join near\n"
        "    select id = shares.id, inverse = near.inverse\n",
        ("postgres", "mysql"),
    ),
    "scalar_of_another_relation": (
        A_JOIN,
        ROW_NUMBER,
        OF_ANOTHER,
        ("postgres", "mysql"),
    ),
    "in_another_relation": (A_JOIN, ROW_NUMBER, IN_ANOTHER, ("postgres", "mysql")),
    # A stage reads it, and the test names the column of the stage.
    "scalar_of_another_relation_by_name": (
        A_JOIN,
        ROW_NUMBER,
        OF_ANOTHER.replace("query result:", "table marked:").replace(
            "where id > 3 or ratio >= scalar lowest.inverse\n    select id",
            "select id, least = scalar lowest.inverse",
        )
        + "query result:\n    from marked\n    where id > 3 or least > 0.5\n    select id\n",
        ("postgres", "mysql"),
    ),
    "in_another_relation_by_name": (
        A_JOIN,
        ROW_NUMBER,
        IN_ANOTHER.replace("query result:", "table marked:").replace(
            "where ratio in inverses\n    select id",
            "select id, hit = ratio in inverses",
        )
        + "query result:\n    from marked\n    where hit\n    select id\n",
        ("postgres", "mysql"),
    ),
    # The value is one of the other relation of the JOIN.
    "a_joined_value": (A_JOIN, ROW_NUMBER, BY_JOINED, ("postgres", "mysql")),
    "a_joined_value_that_cannot_fail": (
        A_JOIN,
        ROW_NUMBER,
        BY_JOINED.replace("1.0 / ", ""),
        (),
    ),
    "scalar_of_another_relation_that_cannot_fail": (
        A_JOIN,
        ROW_NUMBER,
        OF_ANOTHER.replace("1.0 / ", ""),
        (),
    ),
    "in_another_relation_that_cannot_fail": (
        A_JOIN,
        ROW_NUMBER,
        IN_ANOTHER.replace("1.0 / ", ""),
        (),
    ),
    "scalar_that_cannot_fail": (
        A_JOIN,
        ROW_NUMBER,
        BY_ROW.format("shares.ratio").replace("1.0 / ", "") + BY_SCALAR,
        (),
    ),
    "scalar_among_the_outputs": (
        A_JOIN,
        ROW_NUMBER,
        BY_ROW.format("shares.ratio")
        + "    select id, inverse = scalar nearest.inverse\n",
        (),
    ),
    # A test of the group key goes below the groups, and past the later test of their count.
    "a_test_of_the_groups": (
        "table step:\n    from rows\n    group by ratio\n    select id = count(), ratio\n",
        "rank() window(order by id)",
        "table halves:\n    from shares\n    where share > 0.5\n    select id\n"
        "query result:\n    from halves\n    where id > 3\n    select id\n",
        ("postgres", "mysql"),
    ),
    # No row is dropped below, and the two tests keep their order.
    "a_test_beside": (
        NO_TEST,
        ROW_NUMBER,
        "query result:\n    from shares\n    where twice > 1.0 and 0.5 / ratio > 1.0\n"
        "    select id\n",
        (),
    ),
    "no_dropped_row": (NO_TEST, ROW_NUMBER, BY_VALUE, ()),
    "no_test_of_the_value": (
        A_JOIN,
        ROW_NUMBER,
        "query result:\n    from shares\n    where id > 1\n    select id, share\n",
        (),
    ),
    "a_limit_between": (
        A_JOIN,
        ROW_NUMBER,
        "query first:\n    from shares\n    select id, share\n    order by id\n    limit 9\n"
        "query result:\n    from first\n    where share > 0.5\n    select id\n",
        (),
    ),
}


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("shape", sorted(KEPT_APART))
def test_a_project_stage_keeps_what_keeps_it_apart_from_a_test_that_can_fail(
    built, tmp_path, target, shape
):
    """The server would else divide for a row that the JOIN or the test drops."""
    step, column, reader, kept = KEPT_APART[shape]
    item, _ = built(target)
    head = item["source"].partition("table first:")[0]
    query = (
        f"{head}{step}table ids:\n    from rows\n    select id\n"
        "table seen:\n    from step\n    select id\n"
        "table shares:\n    from step\n"
        "    select id, ratio, share = 1.0 / ratio, twice = ratio * 2.0, "
        f"place = {column}\n{reader}"
    )
    _, document = probe.compile_case(tmp_path, query, item["contract"])
    sql = json.loads(document)["sql"]
    apart = " OVER (" if "window(" in column else " IN (SELECT "
    assert (apart in sql) == (target in kept), sql


@pytest.mark.parametrize("fails", (True, False))
def test_mysql_keeps_a_later_test_behind_the_test_of_a_window(built, tmp_path, fails):
    """Only `known` keeps the later test from going below the window by the key that it partitions
    by, where it would ask for `inverses` before the test of the window has dropped a row."""
    item, _ = built("mysql")
    head = item["source"].partition("table first:")[0]
    query = (
        f"{head}table ids:\n    from rows\n    select id\n"
        "table shares:\n    from rows\n    select id, ratio, known = id in ids, "
        "place = rank() window(partition by ratio order by id)\n"
        "table firsts:\n    from shares\n    where place == 1\n    select id, ratio\n"
        + IN_ANOTHER.replace("from shares", "from firsts")
    )
    if not fails:
        query = query.replace("1.0 / ", "")
    _, document = probe.compile_case(tmp_path, query, item["contract"])
    sql = json.loads(document)["sql"]
    assert (sql.count(" IN (SELECT ") == 2) == fails, sql


def test_postgres_keeps_the_second_read_of_a_scalar_that_a_later_test_reads(
    built, tmp_path
):
    """The two reads make PostgreSQL store `near`, so it computes the scalar after the JOIN. The
    test reads the scalar alone, and no value of the row that the scalar reads."""
    item, _ = built("postgres")
    head = item["source"].partition("table first:")[0]
    query = (
        head
        + A_JOIN
        + BY_ROW.format("rows.ratio")
        .replace("query result:", "table near:")
        .replace("shares", "step")
        + "    select id, inverse = scalar nearest.inverse\n"
        "table others:\n    from near\n    select id\n"
        "table picked:\n    from near\n    where inverse > 0.5\n    select id\n"
        "table flagged:\n    from picked\n    select id, again = id in others\n"
        "query result:\n    from flagged\n    select id\n"
    )
    _, document = probe.compile_case(tmp_path, query, item["contract"])
    sql = json.loads(document)["sql"]
    assert " IN (SELECT " in sql, sql


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("test", ("share > 0.5", "id > 5"))
def test_a_project_statement_keeps_a_column_for_which_pietto_keeps_a_relation_apart(
    built, tmp_path, target, test
):
    """Only `total` makes the chain so long that Pietto keeps one of its steps apart."""
    item, _ = built(target)
    head = item["source"].partition("table first:")[0]
    step = "table s{}:\n    from s{}\n    select id, ratio, total = coalesce(total, total + ratio)\n"
    query = (
        head
        + A_JOIN
        + "table s0:\n    from step\n    select id, ratio, total = ratio\n"
        + "".join(step.format(at, at - 1) for at in range(1, 12))
        + "table shares:\n    from s11\n    select id, total, share = 1.0 / ratio\n"
        f"query result:\n    from shares\n    where {test}\n    select id\n"
    )
    _, document = probe.compile_case(tmp_path, query, item["contract"])
    sql = json.loads(document)["sql"]
    apart = {"postgres": "__pietto_apart", "mysql": "LIMIT 18446744073709551615"}[
        target
    ]
    assert (apart in sql) == (test == "share > 0.5"), sql


@pytest.mark.parametrize("test", ("share > 0.5", "id > 5"))
def test_mysql_keeps_the_second_read_that_keeps_a_test_out_of_a_stored_relation(
    built, tmp_path, test
):
    """MySQL stores `marked` for its `in`, but takes a test into it, below the JOIN. The two copies
    of a relation that a statement reads twice end in a LIMIT, which no test passes."""
    item, _ = built("mysql")
    head = item["source"].partition("table first:")[0]
    query = (
        f"{head}{A_JOIN}table ids:\n    from rows\n    select id\n"
        "table marked:\n    from step\n    select id, share = 1.0 / ratio, hit = id in ids\n"
        "table seen:\n    from marked\n    where hit\n    select id\n"
        f"table shares:\n    from marked\n    where {test}\n"
        "    select id, hit, again = id in seen\n"
        "query result:\n    from shares\n    select id, hit\n"
    )
    _, document = probe.compile_case(tmp_path, query, item["contract"])
    sql = json.loads(document)["sql"]
    assert (sql.count("LIMIT 18446744073709551615") == 2) == (test != "id > 5"), sql


TOTALS = """table totals:
    from rows
    select id, place = row_number() window(order by id), total = sum(id) window(order by id)
"""
# MySQL stores `ranked`, which `placed`, read twice, reads beside another reader.
RANKED = """table ranked:
    from rows
    select id, place = row_number() window(order by id)
table placed:
    from ranked
    select id, place, last = rank() window(order by id desc)
"""
TOTALS_JOINED = """query result:
    from totals
    let second = totals
    let third = totals
{}    select id = totals.id, other = second.id
"""
SECOND = "    inner join second on totals.id == second.place\n"
THIRD = "    inner join third on totals.id == third.place\n"


COUNTED = """table ids:
    from rows
    select id
table late:
    from rows
    where id > 3
    select id
table shared:
    intersect distinct ids, late
table counted:
    from shared
    select id, place = row_number() window(order by id)
"""
COUNTED_ONCE = "query result:\n    from counted\n    where id > 5\n    select id\n"
COUNTED_TWICE = """query result:
    from counted
    let second = counted
    left join second on second.id == counted.id
    select id = counted.id, other = second.id
"""


@pytest.mark.parametrize(
    ("relations", "reader", "column", "kept"),
    (
        (TOTALS, TOTALS_JOINED.format(SECOND + THIRD), "SUM(", False),
        (
            TOTALS,
            TOTALS_JOINED.format(SECOND.replace("inner", "full")),
            "SUM(",
            False,
        ),
        (
            RANKED,
            "query result:\n    from placed\n    let second = placed\n"
            "    inner join second on placed.id == second.place\n"
            "    inner join ranked on ranked.id == second.id\n"
            "    select id = placed.id, other = ranked.place\n",
            "RANK() OVER",
            False,
        ),
        # Without the window MySQL would merge `counted`, and `shared` has no second read.
        (COUNTED, COUNTED_TWICE, "ROW_NUMBER() OVER", True),
        # The total of an Int alone would not keep MySQL from merging it.
        (
            COUNTED.replace("place =", "total = sum(id) window(order by id), place ="),
            COUNTED_TWICE,
            "ROW_NUMBER() OVER",
            True,
        ),
        (COUNTED, COUNTED_ONCE, "ROW_NUMBER() OVER", False),
    ),
    ids=(
        "three",
        "full",
        "merged_reads",
        "set twice",
        "set beside a total",
        "set once",
    ),
)
def test_mysql_keeps_the_window_without_which_it_would_read_a_set_twice(
    built, tmp_path, relations, reader, column, kept
):
    """MySQL reads any other relation that it stores as often as a statement asks."""
    item, _ = built("mysql")
    head = item["source"].partition("table first:")[0]
    query = head + relations + reader
    _, document = probe.compile_case(tmp_path, query, item["contract"])
    document = json.loads(document)
    assert document["status"] == "VERIFIED", document["blockers"]
    assert (column in document["sql"]) == kept, document["sql"]


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_relation_that_binds_a_literal_stays_with_the_column_that_reads_it(
    built, tmp_path, target
):
    item, _ = built(target)
    head = item["source"].partition("table first:")[0]
    query = (
        head + "table late:\n    from rows\n    where id > 3\n    select id\n"
        "table later:\n    from late\n    select id\n"
        "table flagged:\n    from rows\n    select id, hit = id in later\n"
        "query result:\n    from flagged\n    select id\n"
    )
    contract = json.loads(item["contract"])
    protocol = {"postgres": "postgres_extended", "mysql": "mysql_prepared"}[target]
    contract["environment"].append(
        {"key": "parameter_protocol", "scope": "statement", "value": protocol}
    )
    for policy, bound in (("bind_safe_literals", 1), ("preserve_literals", 0)):
        _, document = probe.compile_case(
            tmp_path / policy, query, json.dumps(contract), policy
        )
        document = json.loads(document)
        assert document["status"] == "VERIFIED", document["blockers"]
        assert len(document["parameter_uses"]) == bound
        assert (" IN (SELECT " in document["sql"]) == bool(bound), document["sql"]


@pytest.mark.parametrize(("total", "windows"), (("sum", 3), ("max", 2)))
def test_postgres_keeps_the_windows_beside_a_total_and_a_test_of_another(
    built, tmp_path, total, windows
):
    """PostgreSQL stops at the rows of `place` before or after it computes the total, by the order
    of the windows, and an Int total can fail for a row that `place` drops."""
    item, _ = built("postgres")
    head = item["source"].partition("table first:")[0]
    query = (
        head + "table ranked:\n    from rows\n    select:\n        id\n"
        f"        most = {total}(id) window(partition by ratio order by id)\n"
        "        place = rank() window(order by id)\n"
        "        other = rank() window(order by ratio)\n"
        "query result:\n    from ranked\n    where place < 3\n    select id, most\n"
    )
    _, document = probe.compile_case(tmp_path, query, item["contract"])
    sql = json.loads(document)["sql"]
    assert sql.count(" OVER (") == windows, sql


def test_mysql_keeps_the_column_that_keeps_a_test_out_of_a_relation_beside_a_let(
    built, tmp_path
):
    """Beside a LATERAL `let` MySQL merges no `step`, but takes a test into it unless it ends in a
    LIMIT, which it does for `other`: that value can fail and no column tells its missing rows."""
    item, _ = built("mysql")
    head = item["source"].partition("table first:")[0]
    query = (
        head + "table firsts:\n    from rows\n    select id, ratio\n"
        "table near:\n    let close:\n        capture firsts\n        from rows\n"
        "        where rows.id == firsts.id\n        select id = rows.id\n"
        "        order by id\n        limit 1\n"
        "    from firsts\n    let one = close\n    cross join one\n"
        "    select ratio = firsts.ratio\n"
        "table step:\n    from near\n"
        "    select ratio = nullif(ratio, 99.0), other = 100.0 / (ratio + 1.0)\n"
        "table pairs:\n    from step\n    let second = step\n"
        "    left join second on step.ratio == second.ratio\n"
        "    select ratio = second.ratio, other = second.other\n"
        "query result:\n    from pairs\n    where {} > 0.5\n    select ratio\n"
    )
    for tested, kept in (("1.0 / ratio", True), ("ratio", False)):
        _, document = probe.compile_case(
            tmp_path / str(kept), query.format(tested), item["contract"]
        )
        sql = json.loads(document)["sql"]
        assert ("LIMIT 18446744073709551615" in sql) == kept, sql


def test_mysql_keeps_the_column_that_tells_the_rows_that_an_outer_join_misses(
    built, tmp_path
):
    """MySQL would else store `halves`, and divide for rows that the JOIN does not read."""
    item, _ = built("mysql")
    head = item["source"].partition("table first:")[0]
    query = (
        head + "table halves:\n    from rows\n"
        "    select id, other = nullif(id, 7), inverse = 1.0 / ratio\n"
        "query result:\n    from rows\n    left join halves on rows.id == halves.other\n"
        "    select id = rows.id, inverse = halves.inverse\n"
    )
    _, document = probe.compile_case(tmp_path, query, item["contract"])
    sql = json.loads(document)["sql"]
    assert "LIMIT 18446744073709551615" not in sql, sql


# What a relation `step` holds: one table, or a JOIN or a test besides.
STEP_HOLDS = {
    "table": (0, ""),
    "join": (1, "    let other = rows\n    inner join other on rows.id == other.id\n"),
    "outer": (1, "    let other = rows\n    left join other on rows.id == other.id\n"),
    "key": (1, "    where any(r.id == rows.id for r in rows)\n"),
    "test": (
        1,
        "    where not any(r.ratio == rows.ratio and r.id > 7 for r in rows)\n",
    ),
    "test_before_a_join": (
        1,
        "    where any(r.ratio == rows.ratio for r in rows)\n"
        "    let other = rows\n    inner join other on rows.id == other.id\n",
    ),
    "test_before_an_outer_join": (
        1,
        "    where any(r.ratio == rows.ratio for r in rows)\n"
        "    let other = rows\n    left join other on rows.id == other.id\n",
    ),
}
NEAR = "rows.ratio == step.ratio"
PAIR = "    select id = rows.id, other = step.id\n"
STEP_LET = (
    "    let near:\n        capture rows\n        from step\n"
    f"        where {NEAR}\n        select id\n        order by id\n        limit 1\n"
)
# What reads `step`, and the least that it holds there for MySQL to have to store it.
STEP_READERS = {
    "alone": ("    from step\n    group by ratio\n    select ratio, n = count()\n", 2),
    "inner": (
        f"    from rows\n    inner join step on {NEAR}\n{PAIR}",
        1,
    ),
    "outer": (
        f"    from rows\n    left join step on rows.id == step.id\n{PAIR}",
        1,
    ),
    "outer_range": (
        f"    from rows\n    left join step on {NEAR} and step.id > rows.id\n{PAIR}",
        0,
    ),
    "outer_constant": (
        f"    from rows\n    left join step on {NEAR} and step.id > 7\n{PAIR}",
        1,
    ),
    "inner_range": (
        f"    from rows\n    inner join step on {NEAR} and step.id > rows.id\n{PAIR}",
        0,
    ),
    "inner_where": (
        f"    from rows\n    inner join step on {NEAR}\n"
        f"    where step.id != rows.id\n{PAIR}",
        0,
    ),
    "any": (
        "    from rows\n    where any(s.ratio == rows.ratio for s in step)\n    select id\n",
        0,
    ),
    "any_by_key": (
        "    from rows\n    where any(s.id == rows.id for s in step)\n    select id\n",
        1,
    ),
    "value": (
        "    from rows\n    select id, near = any(s.ratio == rows.ratio for s in step)\n",
        0,
    ),
    "in": (
        "    let near:\n        from step\n        select id\n"
        "    from rows\n    where id in near\n    select id\n",
        1,
    ),
    "let": (
        STEP_LET + "    from rows\n    let one = near\n    left join one on True\n"
        "    select id = rows.id, other = one.id\n",
        0,
    ),
    "kept_side": (f"    from step\n    left join rows on {NEAR}\n{PAIR}", 1),
    "missed_join": (
        f"    from step\n    left join rows on {NEAR}\n    let last = rows\n"
        "    right join last on step.id == last.id\n"
        "    select id = last.id, other = step.id\n",
        0,
    ),
    "tested": (
        "    from step\n    where any(r.ratio == step.ratio for r in rows)\n"
        "    select id = step.id\n",
        1,
    ),
    # MySQL asks a test in an `or` for each row of the tables of `step`.
    "tested_or": (
        "    from step\n    where (any(r.ratio == step.ratio for r in rows) or step.id == 7)\n"
        "    select id = step.id\n",
        1,
    ),
    "tested_if": (
        "    from step\n"
        "    where (step.id > 7 if any(r.ratio == step.ratio for r in rows) else True)\n"
        "    select id = step.id\n",
        1,
    ),
}


def _unread(
    built, tmp_path, holds, unread, reader, step="table step:", readers=STEP_READERS
):
    """The MySQL text of `reader` over a `step` with a column that nothing reads."""
    item, _ = built("mysql")
    head = item["source"].partition("table first:")[0]
    query = (
        f"{head}{step}\n    from rows\n{STEP_HOLDS[holds][1]}    select:\n"
        f"        id = rows.id\n        ratio = rows.ratio\n        unread = {unread}\n"
        f"query result:\n{readers[reader][0]}"
    )
    _, document = probe.compile_case(tmp_path, query, item["contract"])
    if reader != "value":  # The replay takes no Bool among these outputs.
        emission_public.decode_public(document)
    return json.loads(document)["sql"]


@pytest.mark.parametrize("holds", STEP_HOLDS)
@pytest.mark.parametrize("reader", STEP_READERS)
def test_mysql_stores_a_searched_relation_without_the_column_that_kept_it_apart(
    built, tmp_path, holds, reader
):
    """MySQL merges no relation with a window. Without one it would search the tables of `step` for
    each row of `rows` where no index serves, or join them as a product: a HAVING keeps it stored."""
    place = "row_number() window(order by rows.id)"
    sql = _unread(built, tmp_path, holds, place, reader)
    apart = STEP_HOLDS[holds][0] >= STEP_READERS[reader][1]
    assert (" HAVING TRUE)" in sql, "ROW_NUMBER()" in sql) == (apart, False), sql


@pytest.mark.parametrize(
    "unread",
    (
        "any(r.id == rows.id and r.id != 1234 for r in rows)",
        "rows.id in few",
        "rows.id not in few",
        "sum(rows.id) window(partition by rows.ratio order by rows.id)",
        "lag(rows.id) window(order by rows.id)",
    ),
)
@pytest.mark.parametrize("reader", ("any", "value", "let"))
def test_mysql_computes_no_column_to_keep_a_relation_stored(
    built, tmp_path, unread, reader
):
    """A test among the outputs of `step` would have MySQL run `materialization=off`, and so search
    `few` for each row."""
    few = "table few:\n    from rows\n    where id != 1234\n    select id\ntable step:"
    sql = _unread(built, tmp_path, "join", unread, reader, few)
    assert " HAVING TRUE)" in sql, sql
    left_out = ("1234", " OVER (", "materialization=off")
    assert not any(text in sql for text in left_out), sql


def test_mysql_stores_the_last_of_the_steps_that_read_one_another(built, tmp_path):
    """The last is enough, which `rows` finds by a key."""
    item, _ = built("mysql")
    head = item["source"].partition("table first:")[0]
    query = (
        f"{head}table first:\n    from rows\n    select:\n        id\n        ratio\n"
        "        early = lag(id) window(order by id)\n"
        "table step:\n    from first\n    where id < 7\n    select:\n        id\n"
        "        ratio\n        near = any(r.id == first.id for r in rows)\n"
        "        unread = row_number() window(order by id)\n"
        "query result:\n    from rows\n    where any(s.ratio == rows.ratio for s in step)\n"
        "    select id\n"
    )
    _, document = probe.compile_case(tmp_path, query, item["contract"])
    sql = json.loads(document)["sql"]
    assert (sql.count(" OVER ("), sql.count("EXISTS (")) == (0, 1), sql
    assert sql.count(" HAVING TRUE)") == 1, sql
    assert sql.index(" WHERE (") < sql.index(" HAVING TRUE)"), sql


def test_mysql_computes_a_relation_that_it_has_to_store_once(built, tmp_path):
    """As one with the window: two reads of it name it, each in a SELECT of its own."""
    item, _ = built("mysql")
    head = item["source"].partition("table first:")[0]
    query = (
        f"{head}table step:\n    from rows\n{STEP_HOLDS['join'][1]}"
        "    select:\n        id = rows.id\n        ratio = rows.ratio\n"
        "        unread = row_number() window(order by rows.id)\n"
        f"query result:\n    from rows\n    left join step on {NEAR}\n"
        "    where any(s.ratio == rows.ratio for s in step)\n"
        f"{PAIR}"
    )
    _, document = probe.compile_case(tmp_path, query, item["contract"])
    sql = json.loads(document)["sql"]
    assert (sql.count(" HAVING TRUE)"), sql.count(" INNER JOIN ")) == (1, 1), sql
    assert sql.count("(SELECT * FROM ") == 1, sql


@pytest.mark.parametrize(
    ("unread", "limited"),
    (
        ("any(r.id == rows.id for r in rows)", True),
        ("row_number() window(order by id)", False),
    ),
)
def test_mysql_keeps_the_limit_of_a_relation_over_one_that_lost_a_subquery(
    built, tmp_path, unread, limited
):
    """An `any` among the outputs of `step` counts for the LIMIT of `pair`, an outer JOIN beside a
    test, and a window does not. MySQL stores `step`, but would search `pair` for each row."""
    item, _ = built("mysql")
    head = item["source"].partition("table first:")[0]
    query = (
        f"{head}table step:\n    from rows\n{STEP_HOLDS['test'][1]}".replace(
            "not any", "any"
        )
        + "    select:\n        id\n        ratio\n"
        f"        unread = {unread}\n"
        "table pair:\n    from step\n    left join rows on rows.ratio == step.ratio\n"
        "    select id = step.id, ratio = rows.ratio\n"
        "query result:\n    from rows\n"
        "    where any(p.ratio == rows.ratio and p.id > rows.id for p in pair)\n    select id\n"
    )
    _, document = probe.compile_case(tmp_path, query, item["contract"])
    sql = emission_public.decode_public(document)["sql"]
    assert " HAVING TRUE)" in sql, sql
    assert (" LIMIT 18446744073709551615)" in sql) == limited, sql


def test_mysql_stores_no_relation_for_a_value_that_did_not_keep_it_apart(
    built, tmp_path
):
    """MySQL merges a relation with a subquery that reads no column of its row."""
    most = "table most:\n    from rows\n    select top = max(id)\ntable step:"
    for unread, apart in (
        ("scalar most.top", False),
        ("coalesce(rows.id, scalar most.top)", True),
    ):
        path = tmp_path / str(apart)
        sql = _unread(built, path, "join", unread, "any", most)
        assert (" HAVING TRUE)" in sql) == apart, sql
        assert "MAX(" not in sql, sql


def test_mysql_stores_a_relation_read_twice_that_lost_a_value(built, tmp_path):
    """Read twice, a relation with such a subquery had the LIMIT of `mysql_copies` in each read."""
    most = "table most:\n    from rows\n    select top = max(id)\ntable step:"
    twice = (
        "    from step\n    where any(s.ratio == step.ratio for s in step)\n"
        "    select id = step.id\n"
    )
    readers = {**STEP_READERS, "twice": (twice, 0)}
    sql = _unread(
        built, tmp_path, "join", "scalar most.top", "twice", most, readers=readers
    )
    assert " HAVING TRUE)" in sql and "MAX(" not in sql, sql


def test_mysql_stores_a_relation_below_an_output_that_reads_another(built, tmp_path):
    """MySQL merges a relation with a `scalar` that reads no row of it. One with an `any` that is
    read is stored, but the test below the window would run for each row in an outer JOIN."""
    item, _ = built("mysql")
    head = item["source"].partition("table first:")[0]
    query = (
        head + "table most:\n    from rows\n    select top = max(id)\n"
        "table step:\n    from rows\n    where any(r.ratio == rows.ratio for r in rows)\n"
        "    select:\n        id\n        ratio\n        seen = {}\n"
        "        unread = row_number() window(order by id)\n"
        "query result:\n    from rows\n    left join step on rows.id == step.id\n"
        "    select id = rows.id, seen = step.seen\n"
    )
    for at, seen in enumerate(
        ("scalar most.top", "any(r.id == rows.id for r in rows)")
    ):
        _, document = probe.compile_case(
            tmp_path / str(at), query.format(seen), item["contract"]
        )
        sql = json.loads(document)["sql"]
        assert " HAVING TRUE)" in sql and "<> 0" not in sql, sql
        assert "ROW_NUMBER()" not in sql, sql


def test_mysql_keeps_the_window_that_keeps_the_check_of_a_total_above_a_test(
    built, tmp_path
):
    """MySQL checks the total of an Int where a statement reads it, after its windows."""
    item, _ = built("mysql")
    head = item["source"].partition("table first:")[0]
    query = (
        head + "table totals:\n    from rows\n    select:\n        id\n"
        "        total = sum(id) window(order by id)\n"
        "        place = rank() window(order by ratio)\n"
        "table firsts:\n    from totals\n    where place < 3\n    select id, total\n"
        "table numbered:\n    from firsts\n"
        "    select id, total, other = row_number() window(order by id)\n"
        "query result:\n    from numbered\n    where {} > 3\n    select id\n"
    )
    for tested, kept in (("total", True), ("id", False)):
        _, document = probe.compile_case(
            tmp_path / tested, query.format(tested), item["contract"]
        )
        sql = json.loads(document)["sql"]
        assert ("ROW_NUMBER()" in sql) == kept, sql


def test_mysql_keeps_a_quantile_that_keeps_a_test_of_a_key_above_the_groups(
    built, tmp_path
):
    """MySQL ranks the rows of a quantile in a derived table, and takes a test of a group key below
    a GROUP BY without one."""
    item, _ = built("mysql")
    head = item["source"].partition("table first:")[0]
    query = (
        f"{head}{A_JOIN}table groups:\n    from step\n    group by inverse\n"
        "    select inverse, middle = median(id)\n"
        "query result:\n    from groups\n    where inverse > 0.5\n    select inverse\n"
    ).replace("ratio = rows.ratio", "inverse = 1.0 / rows.ratio")
    _, document = probe.compile_case(tmp_path, query, item["contract"])
    sql = json.loads(document)["sql"]
    assert "ROW_NUMBER()" in sql, sql


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_window_stays_where_its_partitions_keep_a_test_that_can_fail_above_another(
    built, tmp_path, target
):
    """A server takes a test below windows that all partition by its column, `id` here once
    `newest` is gone, and so before the test of `place`."""
    item, _ = built(target)
    head = item["source"].partition("table first:")[0]
    query = (
        head + "table ranked:\n    from rows\n    select:\n        id\n        ratio\n"
        "        place = row_number() window(partition by ratio order by id)\n"
        "        newest = row_number() window(order by id desc)\n"
        "query result:\n    from ranked\n    where place == 1{}\n    select id\n"
    )
    for test, windows in ((" and 1.0 / ratio > 0.5", 2), (" and ratio > 0.5", 1)):
        _, document = probe.compile_case(
            tmp_path / str(windows), query.format(test), item["contract"]
        )
        sql = json.loads(document)["sql"]
        assert sql.count("ROW_NUMBER()") == windows, sql


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("kind", ("inner", "left", "full"))
def test_a_joined_table_can_have_the_name_of_an_alias_of_the_sql(
    built, tmp_path, target, kind
):
    item, _ = built(target)
    head = item["source"].partition("table first:")[0]
    query = (
        f"{head}query result:\n    from rows\n    let other = rows\n"
        f"    {kind} join other on rows.id == other.id\n"
        "    select id = rows.id, text = other.text\n"
    )
    contract = json.loads(item["contract"])
    contract["sources"][0]["relation"]["name"] = "m0"
    _, document = probe.compile_case(tmp_path, query, json.dumps(contract).encode())
    document = json.loads(document)
    assert document["status"] == "VERIFIED", document["blockers"]
    quote = '"' if target == "postgres" else "`"
    assert f".{quote}m0{quote} AS {quote}m1{quote}" in document["sql"]


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_project_statement_leaves_out_a_relation_that_only_left_out_columns_read(
    built, tmp_path, target
):
    item, _ = built(target)
    head = item["source"].partition("table first:")[0]
    query = (
        head + "table groups:\n    from rows\n    group by text\n"
        "    select text, most = max(id)\n"
        "table flagged:\n    from rows\n"
        "    select id, hit = any(g.most == rows.id for g in groups)\n"
        "query result:\n    from flagged\n    select id{}\n"
    )
    for output, there in ((", hit", True), ("", False)):
        _, document = probe.compile_case(
            tmp_path / str(there), query.format(output), item["contract"]
        )
        sql = json.loads(document)["sql"]
        assert ("GROUP BY" in sql) == there, sql


@pytest.mark.parametrize(
    "query,written",
    (
        (
            "    from rows\n    select c2 = id, n = id\n    order by text, id\n",
            "`__pietto_input1` ORDER BY `__pietto_input1`.`c2` ASC, `__pietto_input1`.`c3` ASC",
        ),
        (
            "    from rows\n    select C2 = id, n = id\n    order by text, id\n    limit 3\n",
            "`__pietto_input1` ORDER BY `__pietto_input1`.`c2` ASC, `__pietto_input1`.`c3` ASC",
        ),
        (
            "    from rows\n    select c4 = id, n = id\n    order by text, id\n",
            "`t0` ORDER BY `t0`.`c2` ASC, `t0`.`c3` ASC",
        ),
        # MySQL's parser drops the unary plus of an output.
        (
            "    from rows\n    select c2 = +id, n = id\n    order by text, id\n",
            "`__pietto_input1` ORDER BY `__pietto_input1`.`c2` ASC, `__pietto_input1`.`c3` ASC",
        ),
        # No name of the program: the keys of a group change places.
        (
            "    from rows\n    let a = rows\n    inner join a on a.id == rows.id\n"
            "    let z = rows.id + 1\n    group by a.id, rows.id\n"
            "    select k = a.id, i = rows.id, n = count()\n",
            " GROUP BY ",
        ),
        # Nor here: one relation tests a column for None, and another one places None by it.
        (
            '    from rows\n    select id, v = text is None, w = nullif(text, "x")\n    order by w, id\n',
            "ORDER BY `__pietto_input1`.`c2` IS NULL, `__pietto_input1`.`c2` ASC",
        ),
        (
            "    from rows\n    select id, v = +id is None, w = nullif(id, 1)\n    order by w, id\n",
            "ORDER BY `__pietto_input1`.`c2` IS NULL, `__pietto_input1`.`c2` ASC",
        ),
    ),
)
def test_a_mysql_project_key_is_never_read_as_an_output(
    built, tmp_path, query, written
):
    """MySQL takes `t0`.`c2` in ORDER BY for the output `c2` where the column comes from a table
    that it knows by `t0` too, as below a view. Such a SELECT has an alias that no other has."""
    item, _ = built("mysql")
    head = item["source"].partition("table first:")[0]
    source = head + "query result:\n" + query
    _, document = probe.compile_case(tmp_path, source, item["contract"])
    document = json.loads(document)
    assert document["status"] == "VERIFIED"
    assert written in without_alias_digest(document["sql"])
    emission_public.decode_public(json.dumps(document).encode())
    # A view that is made of this SQL has the alias inside it, and its reader another one.
    contract = json.loads(item["contract"])
    contract["sources"][0]["relation"]["name"] = "view"
    _, reader = probe.compile_case(
        tmp_path / "view", source, json.dumps(contract).encode()
    )
    aliases = [
        set(re.findall(r"__pietto_input\w+", text))
        for text in (document["sql"], json.loads(reader)["sql"])
    ]
    assert len(aliases[0]) == len(aliases[1]) and aliases[0].isdisjoint(aliases[1])

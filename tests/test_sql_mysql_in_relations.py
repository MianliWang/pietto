"""The relation of an `in` or a `not in` on MySQL, which computes it once and then reads a column within a
value as the first column that the equalities of its class name."""

import contextlib
import json
import re
import sqlite3

import pytest

import _pietto_sql_emission as probe
import _pietto_sql_emission_public as emission_public

READ = """table r0:
    from lhs
    let r = rhs
{joins}    select:
        v = {column}
query result:
    from rhs
    where {test}
    select:
        a = rhs.id
"""
NOT_IN = "rhs.key not in r0"
ON = "    inner join r on "


def emit(tmp_path, target, body, link=False, policy="preserve_literals"):
    item = probe.join_witness(target, body, link=link, policy=policy)
    _, outcome = probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    doc = emission_public.decode_public(outcome)
    assert doc["status"] == "VERIFIED", (doc["blockers"], doc["diagnostics"])
    return doc


def plain(doc):
    """The SQL of `doc` with the names of the source."""
    sql = doc["sql"].replace("`m0`", "lhs").replace("`m1`", "r")
    return sql.replace("`key value`", "key").replace("`", "")


@pytest.mark.parametrize(
    ("on", "ordered"),
    [
        ("r.key == lhs.key and r.id == lhs.key + 0", "(lhs.key = r.key)"),
        ("lhs.key == r.key and r.id == lhs.key + 0", "(lhs.key = r.key)"),
        ("lhs.key == r.key and lhs.id == r.key + 0", "(r.key = lhs.key)"),
        (
            "r.key in (lhs.key) and same_value(r.id, lhs.key + 0)",
            "(lhs.key IN (r.key))",
        ),
        ("not r.key != lhs.key and r.id in (-lhs.key)", "(NOT (lhs.key <> r.key))"),
        ("r.key == lhs.key and same_value(r.id, lhs.key)", "(lhs.key = r.key)"),
        (
            "r.key == lhs.key and (r.id == lhs.key + 0 or r.id is None)",
            "(lhs.key = r.key)",
        ),
    ],
)
@pytest.mark.parametrize(
    "test", (NOT_IN, "(rhs.id in r0 or rhs.key == 1)", "rhs.key in r0")
)
def test_mysql_names_the_column_first_that_a_value_of_the_relation_reads(
    tmp_path, on, ordered, test
):
    """MySQL 8.4.13 takes the equality of the test out of the WHERE of its relation and then no
    longer sorts the equal columns by the order of the tables: it looked `rhs` up by
    `r.key + 0`, a column of the row that it was looking for."""
    body = READ.format(joins=f"{ON}{on}\n", column="r.id", test=test)
    doc = emit(tmp_path, "mysql", body)
    assert ordered in plain(doc), doc["sql"]
    assert "HAVING TRUE" not in doc["sql"]


TWICE = "(COALESCE({0}) = {1} AND {0} = COALESCE({1}))"


@pytest.mark.parametrize(
    ("joins", "held"),
    [
        (
            f"{ON}lhs.key in (r.key) and r.id == lhs.key + 0 and lhs.id == r.key + 0\n",
            TWICE.format("lhs.key", "r.key"),
        ),
        (
            f"{ON}not r.key != lhs.key and r.id == lhs.key + 0 and lhs.id == -r.key\n",
            "(NOT (COALESCE(r.key) <> lhs.key OR r.key <> COALESCE(lhs.key)))",
        ),
        (
            f"{ON}r.id == lhs.id\n    let s = rhs\n"
            "    inner join s on s.id == r.id and s.key == lhs.id + 0\n",
            TWICE.format("r.order.id", "lhs.order.id"),
        ),
    ],
    ids=["both ways", "not unequal", "a third table"],
)
def test_mysql_finds_no_equality_of_two_columns_that_no_order_repairs(
    tmp_path, joins, held
):
    """Where the values read a column of each table, or an equality of two others can stand first,
    each equality of the class stands twice, and each time another column is in a COALESCE."""
    body = READ.format(joins=joins, column="r.id", test=NOT_IN)
    doc = emit(tmp_path, "mysql", body)
    assert held in plain(doc), doc["sql"]
    assert plain(doc).count("COALESCE(") == (4 if "inner join s" in joins else 2)
    if "inner join s" in joins:
        assert "(m3.order.id <=> m2.c0)" in plain(doc)
        assert "(m3.key <=> m3.order.id)" in plain(doc)
    else:
        assert " <=> " not in plain(doc)
    assert "HAVING" not in doc["sql"]
    with pytest.raises(ValueError):
        emission_public.decode_public(
            probe.encoded({**doc, "sql": doc["sql"].replace("COALESCE", "coalesce")})
        )


@pytest.mark.parametrize(
    ("offset", "policy", "local"),
    [
        (0, "preserve_literals", True),
        (1, "preserve_literals", False),
        (0, "bind_safe_literals", False),
    ],
)
def test_mysql_tests_the_two_columns_of_each_scan_only_for_a_written_zero(
    tmp_path, offset, policy, local
):
    """The extra equality holds only when the added Int is known to be zero."""
    joins = (
        f"{ON}r.key == lhs.key and r.id == lhs.key + {offset} "
        f"and lhs.id == r.key + {offset}\n"
    )
    body = READ.format(joins=joins, column="r.id", test=NOT_IN)
    sql = plain(emit(tmp_path, "mysql", body, policy=policy))
    assert TWICE.format("r.key", "lhs.key") in sql
    assert ("(lhs.order.id <=> lhs.key)" in sql) == local
    assert ("(r.order.id <=> r.key)" in sql) == local
    assert sql.count("?") == (2 if policy == "bind_safe_literals" else 0)


@pytest.mark.parametrize("operator", ["==", ">"])
def test_mysql_uses_a_local_equality_only_when_the_earlier_join_proves_it(
    tmp_path, operator
):
    joins = (
        f"{ON}r.id {operator} lhs.id\n    let s = rhs\n"
        "    inner join s on s.id == r.id and same_value(s.key, lhs.id)\n"
    )
    body = READ.format(joins=joins, column="r.id", test="rhs.id in r0")
    doc = emit(tmp_path, "mysql", body)
    sql = plain(doc)
    assert "(m3.key <=> m2.c0)" in sql
    assert (TWICE.format("m3.key", "m3.order.id") in sql) == (operator == "==")
    if operator == "==":
        changed = doc["sql"].replace(
            "= COALESCE(`m3`.`order.id`)", "= COALESCE(`m3`.`order.ix`)"
        )
        assert changed != doc["sql"]
        with pytest.raises(ValueError):
            emission_public.decode_public(probe.encoded({**doc, "sql": changed}))


def test_mysql_writes_same_value_beside_the_equality_of_its_columns_as_that(tmp_path):
    """Its two COALESCEs would be values of both columns, by which MySQL looks up either table."""
    on = "r.key == lhs.key and same_value(r.key, lhs.key)"
    read = READ.format(joins=f"{ON}{on}\n", column="r.id", test=NOT_IN)
    doc = emit(tmp_path, "mysql", read)
    assert " <=> " not in doc["sql"] and "HAVING" not in doc["sql"], doc["sql"]
    assert plain(doc).count("(r.key = lhs.key)") == 2, doc["sql"]
    # Beside an equality of other columns, or in another condition, it stays.
    other = read.replace("same_value(r.key, lhs.key)", "same_value(r.id, lhs.id)")
    assert "COALESCE(" in emit(tmp_path, "mysql", other)["sql"]


@pytest.mark.parametrize(
    ("joins", "test"),
    [
        (f"{ON}r.key == lhs.key and r.id == lhs.id + 0\n", NOT_IN),
        (f"{ON}r.key == lhs.key and r.id <= lhs.key\n", NOT_IN),
        (
            f"{ON}r.key == lhs.key and r.id == lhs.key + 0\n",
            "not any(z.v == rhs.id for z in r0)",
        ),
        (
            f"{ON}r.key == lhs.key and same_value(r.key, lhs.key)\n",
            "any(z.v == rhs.id for z in r0)",
        ),
        (f"{ON}r.key == lhs.key and r.id + 0 == lhs.key + r.key\n", NOT_IN),
        (f"{ON}r.key == lhs.key and r.id == lhs.key + r.key\n", NOT_IN),
    ],
    ids=[
        "no equal column",
        "a range",
        "not any",
        "any",
        "two computed values",
        "a value of both tables",
    ],
)
def test_mysql_keeps_the_sql_of_other_relations(tmp_path, joins, test):
    """MySQL looks up by no range, by no two computed values and by no value of the table itself, and
    computes the relation of an EXISTS never once for all rows."""
    body = READ.format(joins=joins, column="r.id", test=test)
    doc = emit(tmp_path, "mysql", body)
    assert "(r.key = lhs.key)" in plain(doc), doc["sql"]
    assert "HAVING" not in doc["sql"]
    assert ("same_value" in joins) == (" <=> " in doc["sql"])


def test_a_limit_and_postgres_keep_the_order_of_the_author(tmp_path):
    joins = f"{ON}r.key == lhs.key and r.id == lhs.key + 0\n"
    body = READ.format(joins=joins, column="r.id", test=NOT_IN)
    doc = emit(tmp_path, "postgres", body)
    assert '("m1"."key value" = "m0"."key value")' in doc["sql"], doc["sql"]
    limited = body.replace(
        "query result", "        k = lhs.id\n    order by k\n    limit 9\nquery result"
    )
    limited = limited.replace("in r0", "in r1").replace(
        "query result", "table r1:\n    from r0\n    select:\n        v\nquery result"
    )
    doc = emit(tmp_path, "mysql", limited)
    assert "(r.key = lhs.key)" in plain(doc), doc["sql"]


def test_mysql_turns_the_equality_of_a_relationship_too(tmp_path):
    joins = "    inner join r on link(lhs, r)\n    where {}\n"
    orders = []
    for read in ("r.key == lhs.id + 0", "lhs.key == r.id + 0"):
        body = READ.format(joins=joins.format(read), column="r.id", test=NOT_IN)
        sql = emit(tmp_path, "mysql", body, link=True)["sql"]
        orders.append(re.findall(r"\((`m\d`\.`[^`]+`) = (`m\d`\.`[^`]+`)\)", sql))
    [first], [second] = orders
    assert first == second[::-1]


def test_a_same_value_of_a_class_without_an_order_stays_one_for_each_reader(tmp_path):
    """The second test needs no COALESCE, but both read the one text of the equality."""
    body = """table r0:
    from lhs
    let r = rhs
    inner join r on r.key == lhs.key and same_value(r.key, lhs.key)
    select:
        a = lhs.key
        b = r.key
        i = lhs.id
        j = r.id
table r1:
    from r0
    where j == a + 0 and i == b + 0
    select:
        a
table r2:
    from r0
    select:
        b
query result:
    from rhs
    where rhs.key not in r1 and rhs.id not in r2
    select:
        a = rhs.id
"""
    sql = plain(emit(tmp_path, "mysql", body))
    assert TWICE.format("r.key", "lhs.key") in sql, sql
    assert "(COALESCE(r.key) <=> lhs.key AND r.key <=> COALESCE(lhs.key))" in sql
    assert "(r.key = lhs.key)" not in sql


def test_a_same_value_beside_an_equality_that_mysql_pushes_down_stays_one(tmp_path):
    """MySQL would push `a = b` into the SELECTs of the FULL JOIN and lose its condition there, so that
    equality has a COALESCE already, and a second one without it would be pushed instead."""
    body = """table r0:
    from lhs
    let r = rhs
    full join r on r.key == lhs.key
    select:
        a = lhs.key
        b = r.key
        i = r.id
table r1:
    from r0
    where a == b and same_value(a, b)
    select:
        i
query result:
    from rhs
    where rhs.key not in r1
    select:
        a = rhs.id
"""
    sql = emit(tmp_path, "mysql", body)["sql"]
    [where] = re.findall(r"WHERE \(\((.*?)\)\), `", sql)
    equality, same = where.split(") AND (")
    assert equality.count("COALESCE(") == 1, where
    assert same.count(" <=> ") == 2 and same.count("COALESCE(") == 2, where


def test_two_tests_that_need_two_orders_of_one_equality_have_it_twice(tmp_path):
    body = """table r0:
    from lhs
    let r = rhs
    inner join r on r.key == lhs.key
    select:
        a = lhs.key
        b = r.key
        i = lhs.id
        j = r.id
table r1:
    from r0
    where j == a + 0
    select:
        i
table r2:
    from r0
    where i == b + 0
    select:
        j
query result:
    from rhs
    where rhs.key not in r1 and rhs.key not in r2
    select:
        a = rhs.id
"""
    doc = emit(tmp_path, "mysql", body)
    assert TWICE.format("r.key", "lhs.key") in plain(doc), doc["sql"]


@pytest.mark.parametrize(
    "test",
    (
        "any(z.id == r.id and z.key + 0 == lhs.key for z in rhs)",
        "not any(z.key == lhs.key for z in rhs)",
        "lhs.key in keys",
    ),
)
def test_mysql_computes_no_relation_with_a_test_once(tmp_path, test):
    """Such a statement has a hint under which MySQL computes the `not in` for each row, or stores the
    relation by itself. It finds the equalities then, so they stand as the author wrote them."""
    keys = """table keys:
    from rhs
    where rhs.key is not None
    select:
        k = rhs.key
"""
    joins = f"{ON}r.key == lhs.key and r.id == lhs.key + 0\n    where {test}\n"
    body = keys + READ.format(joins=joins, column="r.id", test=NOT_IN)
    doc = emit(tmp_path, "mysql", body)
    apart = (
        " LIMIT 18446744073709551615" if "not any" in test else ",materialization=off"
    )
    assert apart in doc["sql"]
    assert "(r.key = lhs.key)" in plain(doc), doc["sql"]


@pytest.mark.parametrize(
    "on",
    [
        "(r.key == lhs.key and r.id == lhs.key + 0) or r.id is None",
        "(r.key == lhs.key and r.id == lhs.key + 0) or (r.id > 0 and 1 == 2)",
        "not ((r.key != lhs.key or r.id != lhs.key + 0) and r.id is not None)",
    ],
)
def test_mysql_orders_an_equality_when_an_or_can_collapse(tmp_path, on):
    """The other arm can be false even though it reads a column."""
    body = READ.format(joins=f"{ON}{on}\n", column="r.id", test=NOT_IN)
    op = "<>" if "!=" in on else "="
    assert f"(lhs.key {op} r.key)" in plain(emit(tmp_path, "mysql", body))


def test_mysql_keeps_the_null_match_in_another_arm(tmp_path):
    on = "(r.key == lhs.key or r.id > 0) and same_value(r.key, lhs.key)"
    body = READ.format(joins=f"{ON}{on}\n", column="r.id", test=NOT_IN)
    sql = plain(emit(tmp_path, "mysql", body))
    assert " <=> " in sql and TWICE.format("r.key", "lhs.key") in sql


def test_mysql_can_merge_only_part_of_a_wide_membership_relation(tmp_path):
    """Each w4 brings 32 tables. MySQL can store one and merge the join on the computed key."""
    tables = ""
    read = "rhs"
    for i in range(5):
        tables += f"""table w{i}:
    from {read}
    let other = {read}
    inner join other on other.id == {read}.id
    select id = {read}.id
"""
        read = f"w{i}"
    joins = f"""{ON}r.key == lhs.key and r.id == lhs.key + 0
    let u = w4
    let v = w4
    inner join u on u.id == lhs.id
    inner join v on v.id == lhs.id
"""
    body = tables + READ.format(joins=joins, column="lhs.key", test=NOT_IN)
    sql = plain(emit(tmp_path, "mysql", body))
    names = re.search(
        r"lhs é AS (m\d+) INNER JOIN phase66.phase66 rhs é AS (m\d+)", sql
    )
    assert names
    assert TWICE.format(names[2] + ".key", names[1] + ".key") in sql, sql


@pytest.mark.parametrize("flip", [False, True])
def test_mysql_keeps_an_or_arm_out_of_a_shared_lookup(tmp_path, flip):
    value = "r.id == lhs.key + 0"
    arms = (f"(r.key == lhs.key and {value})", f"({value} and r.key > 2)")
    on = " or ".join(reversed(arms) if flip else arms)
    body = f"""query result:
    from lhs
    let r = rhs
{ON}{on}
    select id = lhs.id
"""
    sql = plain(emit(tmp_path, "mysql", body))
    assert "(r.key = COALESCE(lhs.key))" in sql and sql.count("COALESCE(") == 1
    for different in ("r.key > 2", "r.key == lhs.key * 100"):
        other = body.replace(f"({value} and r.key > 2)", different)
        assert "COALESCE(" not in emit(tmp_path, "mysql", other)["sql"]


@pytest.mark.parametrize("flip", [False, True])
def test_mysql_keeps_the_key_of_a_shared_lookup_out_of_one_or_arm(tmp_path, flip):
    """The WHERE can equate the lookup key with a column of its computed value."""
    lookup = "r.id == (lhs.id if lhs.id > 1 else 0)"
    arms = (f"(lhs.key == r.id and {lookup})", lookup)
    on = " or ".join(reversed(arms) if flip else arms)
    body = f"""query result:
    from lhs
    let r = rhs
{ON}{on}
    where r.id == lhs.id
    select id = lhs.id
"""
    sql = plain(emit(tmp_path, "mysql", body))
    assert "(lhs.key = COALESCE(r.order.id))" in sql, sql
    assert sql.count("COALESCE(") == 1
    other = body.replace(on, f"{arms[0]} or r.key == lhs.id + 0")
    assert "COALESCE(" not in plain(emit(tmp_path, "mysql", other))


_MEMBER_IDS = """table ids:
    from lhs
    select key
"""
_MEMBER_QUERY = """query result:
    from rhs
    where:
        {test}
        not any(rhs.id < -5 and x.id == 3 for x in lhs)
    select id
"""


@pytest.mark.parametrize("policy", ["preserve_literals", "bind_safe_literals"])
@pytest.mark.parametrize(
    "test", ["rhs.key not in ids", "rhs.key in ids or rhs.id == 1"]
)
def test_mysql_collects_a_membership_column_without_changing_the_switch(
    tmp_path, policy, test
):
    body = _MEMBER_IDS + _MEMBER_QUERY.format(test=test)
    doc = emit(tmp_path, "mysql", body, policy=policy)
    sql = doc["sql"]
    assert "materialization=off" in sql
    assert " IN (SELECT " in sql and "FROM (SELECT DISTINCT * FROM `p0`)" in sql
    assert "DISTINCT" not in emit(tmp_path, "postgres", body, policy=policy)["sql"]
    with pytest.raises(ValueError):
        emission_public.decode_public(
            probe.encoded({**doc, "sql": sql.replace("DISTINCT", "distinct")})
        )


@pytest.mark.parametrize(
    ("condition", "counted"),
    [
        ("(key is None or key >= 5 and key <= 5) and id <= key", True),
        ("id <= key", True),
        ("key is None and id > 3", False),
        ("(key < 2 or key > 5) and id > 3", False),
    ],
)
def test_mysql_loses_no_value_of_a_membership_set(tmp_path, condition, counted):
    """For a DISTINCT MySQL can read one key of an index for each value and test the condition on it
    alone: a value of a row that passes is then missing, and `not in` holds for it."""
    ids = _MEMBER_IDS.replace("    select", f"    where {condition}\n    select")
    doc = emit(tmp_path, "mysql", ids + _MEMBER_QUERY.format(test="rhs.key not in ids"))
    forms = ("(SELECT DISTINCT * FROM ", " GROUP BY 1 HAVING COUNT(*) > 0)")
    assert [form in doc["sql"] for form in forms] == [not counted, counted]


_ID_KEY = "    id_key = unique(id)\n"
_MEMBER_FLAG = """query result:
    from rhs
    where:
        {where}
        not any(rhs.id < -5 and x.id == 3 for x in lhs)
    select id, seen = rhs.id in ids
"""


def _member_sets(tmp_path, body, declared=_ID_KEY, never_null=False):
    """How many memberships of `body` read a set, where the shape of both tables has these lines."""
    item = probe.join_witness("mysql", body)
    source = item["source"].replace(_ID_KEY, declared)
    contract = json.loads(item["contract"])
    if never_null:
        source = source.replace("Int | None", "Int")
        for table in contract["sources"]:
            table["fields"][1]["representation"]["nullable"] = False
    _, out = probe.compile_case(tmp_path, source, probe.encoded(contract))
    doc = emission_public.decode_public(out)
    assert doc["status"] == "VERIFIED", (doc["blockers"], doc["diagnostics"])
    assert "materialization=off" in doc["sql"]
    return doc["sql"].count("(SELECT DISTINCT * FROM ")


@pytest.mark.parametrize(
    ("declared", "filtered", "sets"),
    [
        (_ID_KEY, "", 1),
        ("    by_key = index(key)\n", "", 0),
        ("    by_key = index(key, id)\n", "", 0),
        # Neither begins with the column, and the last one holds a part of the table.
        ("    by_key = index(id, key)\n", "", 1),
        ("    by_key = index(key) when id > 3\n", "", 1),
        # A plan keeps the fields of a longer key in the order of the shape.
        ("    by_key = unique(key, id)\n", "", 1),
        ("    by_key = index(key)\n", "    where id > 3\n", 0),
        ("    by_key = unique(key)\n", "    where id > 3\n", 0),
    ],
)
def test_mysql_looks_a_member_up_by_a_declared_index(
    tmp_path, declared, filtered, sets
):
    """MySQL builds a set of all values before the first answer, and an index gives one at once."""
    ids = _MEMBER_IDS.replace("    select", filtered + "    select")
    flag = ids + _MEMBER_FLAG.format(where="rhs.id > 0")
    assert _member_sets(tmp_path, flag, declared, never_null=True) == sets
    # Under `or` MySQL need not tell unknown from false, so it looks for no None.
    either = ids + _MEMBER_QUERY.format(test="rhs.key in ids or rhs.id == 1")
    assert _member_sets(tmp_path, either, declared) == sets
    # For these answers it would read each None of the index again for every row.
    assert _member_sets(tmp_path, flag, declared) == 1
    missing = ids + _MEMBER_QUERY.format(test="rhs.key not in ids")
    assert _member_sets(tmp_path, missing, declared) == 1


@pytest.mark.parametrize(
    ("declared", "sets"),
    [
        (_ID_KEY, 0),
        ("    by_id = index(id, key)\n", 0),
        ("    by_key = index(key)\n", 1),
    ],
)
def test_mysql_looks_up_a_value_that_can_be_none_in_an_index_without_none(
    tmp_path, declared, sets
):
    """All rows with None share one answer. Only a None of the index is read again for each row."""
    ids = _MEMBER_IDS.replace("select key", "select id")
    flag = _MEMBER_FLAG.format(where="rhs.id > 0").replace("rhs.id in", "rhs.key in")
    missing = _MEMBER_QUERY.format(test="rhs.key not in ids")
    for body in (ids + flag, ids + missing):
        assert _member_sets(tmp_path, body, declared) == sets


@pytest.mark.parametrize(
    ("where", "sets"),
    [
        ("rhs.id == 7", 0),
        ("-7 == rhs.id", 0),
        ("rhs.id == abs(-7)", 0),
        ("rhs.id in (7, 8, 9)", 0),
        ("rhs.id in (1, 2, 3, 4, 5, 6, 7, 8, 9, 10)", 0),
        ("rhs.id in (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11)", 1),
        ("rhs.id not in (7, 8, 9)", 1),
        ("rhs.id == rhs.key", 1),
        ("rhs.id > 7", 1),
        ("rhs.key == 7", 1),
        ("(rhs.id == 7 or rhs.key == 7)", 1),
    ],
)
def test_mysql_builds_no_set_for_the_rows_of_few_keys(tmp_path, where, sets):
    flag = _MEMBER_IDS + _MEMBER_FLAG.format(where=where)
    assert _member_sets(tmp_path, flag) == sets
    missing = _MEMBER_IDS + _MEMBER_QUERY.format(
        test=f"rhs.key not in ids\n        {where}"
    )
    assert _member_sets(tmp_path, missing) == sets


@pytest.mark.parametrize(("ids", "sets"), [("1, 2, 3", 0), ("1, 2, 3, 4", 1)])
def test_mysql_counts_the_rows_that_two_lists_of_a_key_pick(tmp_path, ids, sets):
    where = f"rhs.id in ({ids}) and rhs.key in (1, 2, 3)"
    flag = _MEMBER_IDS + _MEMBER_FLAG.format(where=where)
    both = "    both = unique(id, key)\n"
    assert _member_sets(tmp_path, flag, both, never_null=True) == sets
    # Where the id alone is a key, the other list picks no more rows.
    assert _member_sets(tmp_path, flag) == 0


def test_mysql_builds_no_set_below_the_test_of_a_key(tmp_path):
    """MySQL merges the relations of a query, but it can run one that a test reads for each row."""
    seen = _MEMBER_IDS + _MEMBER_FLAG.format(where="rhs.id > 0").replace(
        "query result", "table seen"
    )
    one = "query result:\n    from seen\n    where seen.id == 7\n    select id, seen\n"
    assert _member_sets(tmp_path, seen + one) == 0
    twice = """table kept:
    from rhs
    where:
        rhs.key not in ids
        not any(rhs.id < -5 and x.id == 3 for x in lhs)
    select id, key
query result:
    from kept
    where kept.id == 7 and any(z.key == kept.key and z.id != kept.id for z in kept)
    select id
"""
    assert _member_sets(tmp_path, _MEMBER_IDS + twice) == 1
    once = re.sub(r" and any\(z.*", "", twice)
    assert _member_sets(tmp_path, _MEMBER_IDS + once) == 0
    kept = """table kept:
    from rhs
    where rhs.id == 7 and rhs.key not in ids
    select id
query result:
    from lhs
    where:
        any(c.id == lhs.key for c in kept)
        not any(lhs.id < -5 and x.id == 3 for x in rhs)
    select id
"""
    assert _member_sets(tmp_path, _MEMBER_IDS + kept) == 1


def test_mysql_keeps_the_unwrapped_read_for_a_tight_resource_contract(tmp_path):
    body = _MEMBER_IDS + _MEMBER_QUERY.format(test="rhs.key not in ids")
    size = len(emit(tmp_path, "mysql", body)["sql"].encode())
    item = probe.join_witness("mysql", body)
    contract = json.loads(item["contract"])
    contract["environment"].append(
        {
            "scope": "statement",
            "key": "resource_limits",
            "value": {"sql_bytes": size - 1},
        }
    )
    _, out = probe.compile_case(tmp_path, item["source"], probe.encoded(contract))
    doc = emission_public.decode_public(out)
    assert doc["status"] == "VERIFIED"
    assert "materialization=off" in doc["sql"] and "DISTINCT" not in doc["sql"]


def test_mysql_keeps_a_membership_at_the_select_nesting_limit(tmp_path):
    body = _MEMBER_IDS + _MEMBER_QUERY.format(test="rhs.key not in ids").replace(
        "query result", "table parent"
    )
    previous = "parent"
    # ids, its membership read, the filter and the two projections need five levels.
    # These projections bring the path through ids to the server's 64 SELECTs.
    for i in range(59):
        body += f"table chain{i}:\n    from {previous}\n    select id\n"
        previous = f"chain{i}"
    body += f"query result:\n    from {previous}\n    select id\n"
    sql = emit(tmp_path, "mysql", body)["sql"]
    assert "materialization=off" in sql and "DISTINCT" not in sql


def test_mysql_leaves_a_required_read_of_the_same_relation_alone(tmp_path):
    body = _MEMBER_IDS + _MEMBER_QUERY.format(test="rhs.key in ids").replace(
        "select id", "select id, missing = rhs.id not in ids"
    )
    sql = emit(tmp_path, "mysql", body)["sql"]
    assert sql.count(" IN (SELECT ") == 2
    assert sql.count("FROM (SELECT DISTINCT * FROM ") == 1
    assert " NOT IN (SELECT `e2`.`c0` FROM (SELECT DISTINCT *" in sql


def test_mysql_keeps_unknown_and_empty_membership_results(tmp_path):
    body = (
        _MEMBER_IDS
        + """query result:
    from rhs
    where not any(rhs.id < -5 and x.id == 3 for x in lhs)
    select id, missing = rhs.key not in ids
"""
    )
    sql = emit(tmp_path, "mysql", body)["sql"]
    assert "materialization=off" in sql
    assert "FROM (SELECT DISTINCT * FROM `p0`)" in sql
    # These generated SELECTs also run as written on SQLite.
    with contextlib.closing(sqlite3.connect(":memory:")) as db:
        db.execute("ATTACH ':memory:' AS phase66")
        for table in ("lhs", "rhs"):
            db.execute(
                f"CREATE TABLE phase66.`phase66 {table} é` (`order.id`, `key value`)"
            )
        db.execute("INSERT INTO phase66.`phase66 rhs é` VALUES (1,NULL),(2,4),(3,5)")
        assert sorted(db.execute(sql)) == [(1, 1), (2, 1), (3, 1)]
        insert = "INSERT INTO phase66.`phase66 lhs é` VALUES "
        db.execute(insert + "(1,4),(2,4)")
        assert sorted(db.execute(sql)) == [(1, None), (2, 0), (3, 1)]
        db.execute(insert + "(3,NULL),(4,NULL)")
        assert sorted(db.execute(sql)) == [(1, None), (2, 0), (3, None)]


@pytest.mark.parametrize("policy", ["preserve_literals", "bind_safe_literals"])
def test_mysql_keeps_the_membership_set_inside_nested_any(tmp_path, policy):
    body = """table ids:
    from lhs
    where key is not None and key > 3
    select key
table kept:
    from rhs
    where rhs.key not in ids
    select id
query result:
    from lhs
    where any({test} for z in rhs)
    select id
"""

    def lookup(test):
        sql = emit(tmp_path, "mysql", body.format(test=test), policy=policy)["sql"]
        assert "materialization=off" in sql
        assert sql.count("EXISTS (") == 2
        assert "NOT IN (SELECT " in sql and "FROM (SELECT DISTINCT * FROM " in sql
        return sql.count(") <> 0)")

    for key in ("z.id == lhs.key", "lhs.key == z.id"):
        for equality in ("c.id == z.key", "z.key == c.id"):
            inner = f"any({equality} for c in kept)"
            assert lookup(f"{key} and {inner}") == 1
            assert lookup(f"{inner} and {key}") == 1
    # Referencing the root row skips the intermediate lookup in either direction.
    for equality in ("c.id == lhs.key", "lhs.key == c.id"):
        assert lookup(f"z.id == lhs.key and any({equality} for c in kept)") == 0
    assert lookup("any(z.key == c.id for c in kept) or lhs.key == z.id") == 0
    assert lookup("any(z.key == c.id for c in kept) and lhs.key < z.id") == 0


@pytest.mark.parametrize(
    "body",
    [
        _MEMBER_IDS
        + "query result:\n    from rhs\n    where rhs.key not in ids\n    select id\n",
        _MEMBER_IDS + _MEMBER_QUERY.format(test="rhs.key in ids"),
        _MEMBER_IDS + _MEMBER_QUERY.format(test="rhs.key + 1 not in ids"),
        _MEMBER_IDS.replace("select key", "select k = key + 1")
        + _MEMBER_QUERY.format(test="rhs.key not in ids"),
        _MEMBER_IDS
        + _MEMBER_QUERY.format(
            test="any(z.key in ids and z.id == rhs.id for z in lhs)"
        ),
        _MEMBER_IDS.replace("select key", "select id")
        + _MEMBER_QUERY.format(test="rhs.id not in ids"),
        _MEMBER_IDS
        + _MEMBER_QUERY.format(test="rhs.key not in ids").replace(
            "select id", "select id, next_id = rhs.id + 1"
        ),
    ],
    ids=[
        "ordinary",
        "required",
        "computed value",
        "computed relation",
        "required nested in",
        "required nonnull not in",
        "error elsewhere",
    ],
)
def test_mysql_keeps_the_plan_of_an_ordinary_or_failing_membership(tmp_path, body):
    sql = emit(tmp_path, "mysql", body)["sql"]
    assert "DISTINCT" not in sql

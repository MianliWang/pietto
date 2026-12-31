"""Subtotals in projects: the rows of PostgreSQL's SQL against the definition (the plain groups of
every set), the shape of MySQL's, and what a JOIN that repeats rows and a reader of the totals say.
tests/test_sql_grouping_sets_duckdb_sqlite.py has the two other targets."""

from __future__ import annotations

from collections.abc import Callable
import json
from pathlib import Path
from typing import Any

import pytest

import _pietto_cli_public as cli
import _pietto_sql_check_project as projects
from pietto.compiler import compile_all_sql
from pietto.execution import compile_query

Row = tuple[Any, ...]
FIELDS = {
    "id": "Int",
    "g": "Text?",
    "k": "Int?",
    "x": "Int?",
    "f": "Float?",
    "m": "Decimal?",
}
ROWS: tuple[Row, ...] = (
    (1, "a", 1, 10),
    (2, "a", 1, None),
    (3, "a", -2, -7),
    (4, "b", 2, 0),
    (5, "b", None, 5),
    (6, None, 4, 3),
    (7, None, None, None),
)
DECLARATIONS = """\
shape Item:
    id: Int
    g: Text | None
    k: Int | None
    x: Int | None
    f: Float | None
    m: Decimal(6, 2) | None
    item_key = unique(id)

source items: Item = {connector}

"""
FLAG = "f = grouping(none)"
ALL = "select g, k, fg = grouping(g), fk = grouping(k), level = grouping_id(g, k), n = count(), s = sum(x)"
FORMS = {
    "rollup(g, k)": [("g", "k"), ("g",), ()],
    "cube(g, k)": [("g", "k"), ("g",), ("k",), ()],
    "grouping sets((k), (g, k))": [("k",), ("g", "k")],
    "g, rollup(k)": [("g", "k"), ("g",)],
    "rollup(g), rollup(k)": [("g", "k"), ("g",), ("k",), ()],
}


def write(root: Path, target: str, body: str) -> Path:
    connector = projects.CONNECTORS[target].format("items")
    source = projects.source(target, "main.pietto", "items", FIELDS)
    text = DECLARATIONS.format(connector=connector) + body
    return projects.write(
        root, {"main.pietto": text}, projects.contract(target, source)
    )


def outcome(root: Path, target: str, body: str, name: str = "q") -> dict[str, Any]:
    """The document of the query `name`."""
    emitted = compile_all_sql(
        write(root, target, body),
        kind="query",
        dialect=target,
        emission_contract="contract.json",
    )
    batch = json.loads(emitted.document)
    found = [item for item in batch["items"] if item["owner"]["name"] == name]
    assert len(found) == 1, batch
    return found[0]["document"]


def statement(root: Path, target: str, body: str, name: str = "q") -> str:
    document = outcome(root, target, body, name)
    assert document["status"] == "VERIFIED", document
    return document["sql"]


def groups(
    sets: list[tuple[str, ...]], rows: tuple[Row, ...], value: Callable[..., Row]
) -> list[Row]:
    """`value(set, key, members)` for each group of each set; the empty set has one also of no
    row."""
    place = {"g": 1, "k": 2}
    found = []
    for keys in sets:
        members: dict[Row, list[Row]] = {} if keys else {(): []}
        for row in rows:
            members.setdefault(tuple(row[place[key]] for key in keys), []).append(row)
        found += [
            value(keys, dict(zip(keys, key)), group) for key, group in members.items()
        ]
    return found


def total(members: list[Row]) -> int:
    return sum(row[3] for row in members if row[3] is not None)


def whole(keys: tuple[str, ...], key: dict[str, Any], members: list[Row]) -> Row:
    flags = ("g" not in keys, "k" not in keys)
    level = 2 * flags[0] + flags[1]
    return (key.get("g"), key.get("k"), *flags, level, len(members), total(members))


def duckdb_rows(sql: str, rows: tuple[Row, ...] = ROWS) -> list[Row]:
    """PostgreSQL's statement on DuckDB, which has the clause and the flags too."""
    duckdb = pytest.importorskip("duckdb")
    database = duckdb.connect()
    database.execute("CREATE SCHEMA app")
    database.execute(
        "CREATE TABLE app.items (id BIGINT, g VARCHAR, k BIGINT, x BIGINT, f DOUBLE, "
        "m DECIMAL(6, 2))"
    )
    for row in rows:
        database.execute("INSERT INTO app.items (id, g, k, x) VALUES (?, ?, ?, ?)", row)
    found = database.execute(sql.replace("pg_catalog.", "")).fetchall()
    database.close()
    return found


@pytest.mark.parametrize("rows", [ROWS, ()], ids=["rows", "no row"])
@pytest.mark.parametrize("form", FORMS)
def test_each_form_has_the_rows_of_its_sets(
    tmp_path: Path, form: str, rows: tuple[Row, ...]
) -> None:
    body = f"query q:\n    from items\n    group by {form}\n    {ALL}\n"
    found = duckdb_rows(statement(tmp_path, "postgres", body), rows)
    assert sorted(found, key=repr) == sorted(groups(FORMS[form], rows, whole), key=repr)


def test_labels_and_having_read_the_groups_of_every_set(tmp_path: Path) -> None:
    body = """\
query q:
    from items
    group by rollup(g)
    select:
        label = "All" if grouping(g) else coalesce(g, "none")
        n = count()
    having n > 1
"""
    found = duckdb_rows(statement(tmp_path, "postgres", body))
    assert sorted(found) == [("All", 7), ("a", 3), ("b", 2), ("none", 2)]


def test_a_constant_key_is_none_in_its_total_and_its_value_is_no_key(
    tmp_path: Path,
) -> None:
    """`one` is None where a row totals it, in every value; the number 1 is 1 in each row."""
    body = """\
query q:
    from items
    let one = 1
    group by rollup(one)
    select:
        off = grouping(one)
        named = count() + one
        plain = count() + 1
        filled = coalesce(one, 5)
    having count() + 1 > 1 and (grouping(one) or one == 1)
"""
    found = duckdb_rows(statement(tmp_path, "postgres", body))
    assert sorted(found, key=repr) == [(False, 8, 8, 1), (True, None, 8, 5)]


@pytest.mark.parametrize(
    ("low", "lets"),
    [
        ("id", "    let next = id + 1\n"),
        ("low", "    let low = abs(id)\n    let next = abs(id) + 1\n"),
    ],
    ids=["a field", "a computed key"],
)
def test_a_key_that_other_keys_give_is_read_by_its_name_alone(
    tmp_path: Path, low: str, lets: str
) -> None:
    """Where a row totals `next` and not `low`, `low + 1` still has its value."""
    body = f"""\
query q:
    from items
{lets}    where id < 3
    group by rollup({low}, next)
    select {low}, named = next, written = {low} + 1, twice = ({low} + 1) * 2, n = count()
"""
    found = duckdb_rows(statement(tmp_path, "postgres", body))
    assert sorted(found, key=repr) == [
        (1, 2, 2, 4, 1),
        (1, None, 2, 4, 1),
        (2, 3, 3, 6, 1),
        (2, None, 3, 6, 1),
        (None, None, None, None, 2),
    ]


def test_a_total_of_a_key_that_is_never_none_comes_last(tmp_path: Path) -> None:
    """The key may be None in the output, so the order says where None stands."""
    body = """\
query q:
    from items
    where id < 3
    group by rollup(id)
    select id, n = count()
    order by id
"""
    sql = statement(tmp_path, "postgres", body)
    assert duckdb_rows(sql) == [(1, 1), (2, 1), (None, 2)]
    # PostgreSQL's own ASC puts None last; MySQL needs the test.
    assert " IS NULL" in statement(tmp_path, "mysql", body).rpartition("ORDER BY")[2]


@pytest.mark.parametrize(
    ("form", "clause"),
    [
        ("rollup(g, k)", ' GROUP BY ROLLUP ("s0"."g", "s0"."k")'),
        ("cube(g, k)", ' GROUP BY CUBE ("s0"."g", "s0"."k")'),
        ("g, rollup(k)", ' GROUP BY GROUPING SETS (("s0"."g", "s0"."k"), ("s0"."g"))'),
        ("grouping sets((g, k))", ' GROUP BY "s0"."g", "s0"."k"'),
    ],
)
def test_postgresql_has_the_clause_itself(
    tmp_path: Path, form: str, clause: str
) -> None:
    body = (
        f"query q:\n    from items\n    group by {form}\n    select g, k, n = count()\n"
    )
    assert f"{clause})" in statement(tmp_path, "postgres", body)


@pytest.mark.parametrize("flag", ["", "grouping(k)", "grouping_id(g, k)"])
def test_mysql_reads_the_rows_for_extremes_beside_a_flag(
    tmp_path: Path, flag: str
) -> None:
    """MySQL can take a MIN, a MAX or a COUNT(DISTINCT) of a column from the wrong keys of an index
    where it stands beside no other aggregate. A flag reads no row, so it does not count as one."""
    shown = f"f = {flag}, " if flag else ""
    body = (
        "query q:\n    from items\n    where k == x\n    group by grouping sets((g), (k))\n"
        f"    select g, k, {shown}most = max(x), least = min(x), sorts = count_distinct(x)\n"
    )
    sql = statement(tmp_path, "mysql", body)
    for aggregate in ("MAX(", "MIN(", "COUNT(DISTINCT "):
        assert sql.count(aggregate) == sql.count(f"{aggregate}COALESCE(") == 2


@pytest.mark.parametrize(
    ("form", "counted"),
    [("grouping sets((id), (k))", 2), ("cube(id, k)", 1), ("rollup(id, k)", 0)],
)
@pytest.mark.parametrize(("condition", "rows"), [("k == x", True), ("k > 1", False)])
def test_mysql_counts_the_rows_of_sets_of_which_nothing_is_computed(
    tmp_path: Path, form: str, counted: int, condition: str, rows: bool
) -> None:
    """Nobody reads `n`, so that MySQL could read each group from one key of an index and lose those
    whose key fails the condition. It reads the rows for WITH ROLLUP."""
    body = (
        f"table g:\n    from items\n    where {condition}\n    group by {form}\n"
        "    select id, k, n = count(), fk = grouping(k)\n"
        "query q:\n    from g\n    select id, k, fk\n"
    )
    sql = statement(tmp_path, "mysql", body)
    assert sql.count(" HAVING COUNT(*) > 0") == counted * rows, sql


@pytest.mark.parametrize(
    ("form", "rollups", "selects", "guards", "no_rows"),
    [
        ("rollup(g, k)", 1, 1, 1, 1),
        ("cube(g, k)", 1, 2, 1, 1),
        ("g, rollup(k)", 1, 1, 0, 1),
        # Two rollups under one UNION ALL need no SELECT of no row.
        ("cube(g, k), id", 1, 2, 0, 0),
        ("grouping sets((g), (k))", 0, 2, 0, 0),
    ],
)
def test_mysql_has_the_fewest_rollups_and_the_total_of_no_row(
    tmp_path: Path, form: str, rollups: int, selects: int, guards: int, no_rows: int
) -> None:
    body = f"query q:\n    from items\n    group by {form}\n    {ALL}\n"
    sql = statement(tmp_path, "mysql", body)
    # MySQL reads the first row alone of a WITH ROLLUP that is the only SELECT of a derived table and
    # whose input it knows to be one row.
    parts = (" WITH ROLLUP", " UNION ALL ", " LEFT JOIN ", " HAVING COUNT(*) = 0")
    found = [sql.count(part) for part in parts]
    assert found == [rollups, selects - 1 + no_rows, guards, no_rows]
    # A condition of a reader stays above the totals.
    assert " LIMIT 18446744073709551615)" in sql


def test_mysql_gives_a_key_outside_a_rollup_no_type(tmp_path: Path) -> None:
    """NULL in both SELECTs of a UNION ALL is a VARCHAR there, and so would the key be in the others."""
    body = "query q:\n    from items\n    group by grouping sets((g), (), (k))\n    select g, k, n = count()\n"
    sql = statement(tmp_path, "mysql", body)
    assert "SELECT `r`.`c0` AS `c0`, NULL AS `c1`, COALESCE(`r`.`c2`, 0) AS `c2`" in sql


def test_mysql_shows_a_key_as_the_item_that_it_groups_by(tmp_path: Path) -> None:
    """Any other text has a value in a total over the key, or that of a later group."""
    body = (
        "query q:\n    from items\n    group by rollup(f)\n    select f, n = count()\n"
    )
    sql = statement(tmp_path, "mysql", body)
    assert "SELECT `s0`.`f` + 0e0 AS `c0`" in sql
    assert " GROUP BY `s0`.`f` + 0e0 WITH ROLLUP" in sql
    assert "ANY_VALUE" not in sql


@pytest.mark.parametrize("values", ["a = f, b = f", "a = lower(g), b = upper(g)"])
def test_mysql_never_takes_two_keys_for_one(tmp_path: Path, values: str) -> None:
    """It merges `pairs`, and two equal items of a GROUP BY are one key of its rollup."""
    body = f"""\
table pairs:
    from items
    select {values}

query q:
    from pairs
    group by rollup(a, b)
    select a, b, all_b = grouping(b), n = count()
"""
    sql = statement(tmp_path, "mysql", body)
    second = "COALESCE(`s1`.`c1`" if "lower" in values else "COALESCE(`s1`.`c1` + 0e0"
    # Its output, its flag and the GROUP BY.
    assert sql.count(f"{second}, NULL)") == 3, sql


def test_mysql_ranks_a_value_in_the_groups_of_each_set(tmp_path: Path) -> None:
    """The greatest of the medians of the parts is no median of the whole."""
    body = """\
query q:
    from items
    group by rollup(g, k)
    select g, k, level = grouping_id(g, k), middle = median(f)
"""
    sql = statement(tmp_path, "mysql", body)
    assert [sql.count(part) for part in (" WITH ROLLUP", " UNION ALL ")] == [0, 2]
    ranks = [part.partition(")")[0] for part in sql.split("ROW_NUMBER() OVER (")[1:]]
    keys = [
        "PARTITION BY `s0`.`g`, `s0`.`k` ORDER",
        "PARTITION BY `s0`.`g` ORDER",
        "ORDER",
    ]
    assert len(ranks) == 3, sql
    for rank, key in zip(ranks, keys, strict=True):
        assert rank.startswith(key), sql


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_an_average_inside_a_value_is_rounded_once(tmp_path: Path, target: str) -> None:
    """The groups compute what reads aggregates alone, as without grouping sets."""
    body = "query q:\n    from items\n    group by {}\n    select g, r = round(avg(m), 1)\n"
    plain = statement(tmp_path / "plain", target, body.format("g"))
    several = statement(tmp_path / "several", target, body.format("rollup(g)"))
    # Twelve places are those of an average that is an output of its own.
    assert ", 12)" not in plain and ", 12)" not in several


JOINED = """\
query q:
    from items
    let other = items
    inner join other on other.k == items.k
    group by {keys}
    select one = items.id, two = other.id, s = sum(items.x)
"""


@pytest.mark.parametrize(
    ("keys", "accepted"),
    [
        ("items.id, other.id", True),
        # Each item once for each of its peers in the rows of (items.id).
        ("rollup(items.id, other.id)", False),
        ("cube(items.id, other.id)", False),
        # Every set holds the peer.
        ("other.id, rollup(items.id)", True),
        ("grouping sets((items.id, other.id), (other.id))", True),
    ],
)
def test_a_join_repeats_no_row_in_any_set(
    tmp_path: Path, keys: str, accepted: bool
) -> None:
    root = write(tmp_path, "postgres", JOINED.format(keys=keys))
    result = cli.run("check", "--project", root, "--format", "json")
    codes = [item["code"] for item in result.json["diagnostics"]]
    assert codes == ([] if accepted else ["PIE-S2333"])


@pytest.mark.parametrize("mode", ["project", "file"])
@pytest.mark.parametrize(
    ("reads", "accepted"),
    [
        # A flag reads no row, so that a JOIN repeats nothing in it.
        ("least = min(items.x), all_k = grouping(items.k)", True),
        ("level = grouping_id(items.k), n = count()", True),
        ("all_k = grouping(items.k), s = sum(items.x)", False),
    ],
)
def test_a_join_repeats_nothing_in_a_flag(
    tmp_path: Path, mode: str, reads: str, accepted: bool
) -> None:
    body = JOINED.format(keys="rollup(items.k)").replace(
        "one = items.id, two = other.id, s = sum(items.x)", reads
    )
    root = write(tmp_path, "postgres", body)
    where = ("--project", root) if mode == "project" else (root / "main.pietto",)
    result = cli.run("check", *where, "--format", "json")
    codes = [item["code"] for item in result.json["diagnostics"]]
    refused = "PIE-S2333" if mode == "project" else "PIE-S2381"
    assert codes == ([] if accepted else [refused]), result.json


@pytest.mark.parametrize(
    "value", ["1", "2 + 2", '"x"', "True", "1.5", 'lower("K")', "p", "coalesce(p, 1)"]
)
@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_a_flag_over_a_join_takes_a_key_of_no_field(
    tmp_path: Path, target: str, value: str
) -> None:
    body = f"""\
query q(p: Int):
    from items
    let other = items
    inner join other on other.id == items.k
    let one = {value}
    group by rollup(one, items.g)
    select one, flag = grouping(one), level = grouping_id(one, items.g), n = count(), g = items.g
"""
    root = write(tmp_path, target, body)
    run = cli.run("check", "--project", root, "--format", "json")
    assert [item["code"] for item in run.json["diagnostics"]] == [
        "PIE-S2393"
    ] * run.code
    if "p" not in value:
        assert "GROUPING(" in statement(tmp_path, target, body)


def test_the_rows_of_a_constant_key_over_a_join(tmp_path: Path) -> None:
    body = """\
query q:
    from items
    let other = items
    inner join other on other.id == items.k
    let one = 7
    group by rollup(one)
    select one, flag = grouping(one), n = count(), s = sum(items.id)
"""
    joined = [row[0] for row in ROWS if row[2] in {other[0] for other in ROWS}]
    found = duckdb_rows(statement(tmp_path, "postgres", body))
    total = (len(joined), sum(joined))
    assert sorted(found, key=repr) == sorted(
        [(7, False, *total), (None, True, *total)], key=repr
    )


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize(
    ("value", "form", "shown", "by_row"),
    [
        ("items.g is None", "rollup(none)", FLAG, True),
        ("1 if items.g is None else 2", "rollup(none)", FLAG, True),
        ("not (items.g is not None)", "cube(none, items.x)", FLAG, True),
        ("coalesce(items.g is None, False)", "rollup(items.x, none)", FLAG, True),
        ("(None if items.g is None else 1) is None", "rollup(none)", FLAG, True),
        ("(items.g is None) is not None", "rollup(none)", FLAG, True),
        # A GROUPING of the SQL numbers these sets.
        ("items.g is None", "grouping sets ((items.x, none), ())", "items.x", True),
        (
            "items.g is None",
            "grouping sets ((items.x, none, items.k), (items.x))",
            "items.x",
            True,
        ),
        # None reads the key of a set that is no part of a rollup.
        (
            "items.g is None",
            "grouping sets ((items.x, items.k), (items.x), (none))",
            "items.x",
            False,
        ),
        # An output shows the key.
        ("items.g is None", "rollup(none)", f"none, {FLAG}", True),
        ("items.g is None", "grouping sets ((items.x, none), ())", "none", True),
        # No GROUPING reads it, or MySQL knows no other value.
        ("items.g is None", "rollup(none)", "none", False),
        ("items.g is not None", "rollup(none)", FLAG, False),
        ("items.g is None and items.x > 3", "rollup(none)", FLAG, False),
    ],
)
def test_mysql_computes_a_null_test_as_a_key_for_each_row(
    tmp_path: Path, target: str, value: str, form: str, shown: str, by_row: bool
) -> None:
    """MySQL knows `g IS NULL` where the database declares g NOT NULL. Beside a JOIN or a subquery a GROUPING
    of such a key ended the server, where no output shows the key, and a test of the key by a column of
    another table was left out. A source can be a view that joins, so the SQL over one table has the
    same test."""
    keys = f"    let none = {value}\n    group by {form}\n    select {shown}, n = count()\n"
    joined = "query q:\n    from items\n    let other = items\n    left join other on other.id == items.k\n"
    below = f"""\
table told:
    from items
    where any(z.id == items.k for z in items)
    select none = {value}, items.x, items.k

query q:
    from told
    group by {form.replace("none", "told.none").replace("items.", "told.")}
    select {shown.replace("none", "told.none").replace("items.", "told.")}, n = count()
"""
    alone = f"query q:\n    from items\n{keys}"
    for number, body in enumerate((joined + keys, below, alone)):
        sql = statement(tmp_path / str(number), target, body)
        assert ("<=> NULL)" in sql) == (target == "mysql" and by_row), sql
        # An `x IS NULL` within such a test is as known as the test.
        assert not (target == "mysql" and by_row and "IS NULL)" in sql), sql


@pytest.mark.parametrize(
    ("value", "test"),
    [
        ("g is None", "(LENGTH(`s0`.`g`) <=> NULL)"),
        ("not (g is not None)", "(NOT (NOT (LENGTH(`s0`.`g`) <=> NULL)))"),
        ("x is None", "(`s0`.`x` <=> NULL)"),
    ],
)
def test_mysql_tests_a_text_key_by_its_length(
    tmp_path: Path, value: str, test: str
) -> None:
    """A text of a view can join two collations, and MySQL refuses such a text beside NULL."""
    body = f"    let none = {value}\n    group by rollup(none)\n"
    shown = "    select none, f = grouping(none), n = count()\n"
    sql = statement(tmp_path, "mysql", f"query q:\n    from items\n{body}{shown}")
    assert test in sql, sql


@pytest.mark.parametrize(
    ("value", "key", "by_row"),
    [
        ("g is None", "not told.none", True),
        ("g is None", "not (told.none and told.none)", True),
        ("not (g is not None)", "not told.none", True),
        ("g is not None", "not told.none", False),
    ],
)
def test_mysql_computes_a_null_test_of_another_table_under_a_not_for_each_row(
    tmp_path: Path, value: str, key: str, by_row: bool
) -> None:
    """MySQL parses each table by itself, and so it leaves `NOT` before a column whose `g IS NULL` it knows."""
    body = f"""\
table told:
    from items
    select id, k, none = {value}

query q:
    from told
    let other = items
    inner join other on other.id == told.k
    let some = {key}
    group by rollup(some, told.k)
    select told.k, f = grouping(some), n = count()
"""
    sql = statement(tmp_path, "mysql", body)
    assert ("<=> NULL)" in sql, "IS NULL)" in sql) == (by_row, False), sql


@pytest.mark.parametrize(
    ("value", "by_row"),
    [
        # MySQL knows an `any` that reads nothing of the row, and an `in` for a value that it knows.
        ("g is None or any(z.x == 1 for z in items)", True),
        ("g is None and not any(z.x == 1 for z in items)", True),
        ("(g is None) in empty", True),
        ("not ((g is None) in empty)", True),
        ("g is None or any(z.x == items.k for z in items)", False),
        ("(g is None or x > 1) in empty", False),
        # It moves the NOT into the null test alone.
        ("not ((g is None) == True)", True),
        ("(g is None or any(z.x == 1 for z in items)) is None", True),
        ("not (g is None or k is None)", False),
    ],
)
def test_mysql_computes_a_null_test_beside_what_it_knows_for_each_row(
    tmp_path: Path, value: str, by_row: bool
) -> None:
    body = f"""\
table empty:
    from items
    select none = x is None

table told:
    from items
    select id, none = {value}

query q:
    from told
    let other = items
    left join other on other.id == told.id
    group by rollup(told.none)
    select f = grouping(told.none), n = count()
"""
    sql = statement(tmp_path, "mysql", body)
    assert ("<=> NULL)" in sql) == by_row, sql


def test_a_flag_makes_no_new_value_of_a_repeated_one(tmp_path: Path) -> None:
    """`fee` stands once for each item that leads to it: `fee * n` is another value, `fee * level` is not."""
    body = """\
table leads:
    from items
    let to = items
    inner join to on to.id == items.k
    group by items.id, rollup(items.g)
    select one = items.id, fee = max(to.x), n = count(), all_g = grouping(items.g), level = grouping_id(items.id, items.g)

query q:
    from leads
    where all_g
    select s = sum(fee * {by})
"""
    codes = []
    for by in ("n", "level"):
        root = write(tmp_path, "postgres", body.format(by=by))
        result = cli.run("check", "--project", root, "--format", "json")
        codes.append([item["code"] for item in result.json["diagnostics"]])
    assert codes == [[], ["PIE-S2333"]]


@pytest.mark.parametrize("by", ["rollup(picked)", "rollup(picked, k)"])
def test_a_parameter_that_where_fixes_is_none_in_its_total(
    tmp_path: Path, by: str
) -> None:
    body = f"""\
query q(wanted: Text):
    let t:
        from items
        let picked = wanted
        where g == wanted
        group by {by}
        select picked, total = sum(id), all_k = {"True" if by == "rollup(picked)" else "grouping(k)"}
    from t
    where all_k
    select s = sum(total)
"""
    root = write(tmp_path, "postgres", body)
    run = cli.run("check", "--project", root, "--format", "json")
    assert [item["code"] for item in run.json["diagnostics"]] == ["PIE-S2333"]


@pytest.mark.parametrize("alias", ["x", "score"])
def test_a_constant_let_is_none_in_subtotal_order_and_window_keys(
    tmp_path: Path, alias: str
) -> None:
    """The field x shares its name with an output in the first case."""
    head = f"""\
query q:
    from items
    let fixed = 7
    group by g, rollup(fixed)
    select g, fixed, whole = grouping(fixed), {alias} = grouping_id(g) + fixed, n = count()"""
    limited = head + f"\n    order by {alias} desc, g, whole, fixed\n    limit 2\n"
    ranked = (
        head + ", w = rank() window(order by grouping_id(g), grouping_id(g) + fixed)"
        "\n    order by g, whole, fixed\n"
    )
    for target in ("postgres", "mysql"):
        for name, body in (("limited", limited), ("ranked", ranked)):
            root = tmp_path / target / name
            sql = statement(root, target, body)
            run = cli.run("emit-sql", root / "main.pietto", "--dialect", target)
            assert run.code == 0, run.err
            if target == "postgres":
                statements = (sql, run.text)
                for query in statements:
                    if name == "limited":
                        assert duckdb_rows(query) == [
                            ("a", 7, False, 7, 3),
                            ("b", 7, False, 7, 2),
                        ]
                    else:
                        assert duckdb_rows(query) == [
                            (
                                g,
                                None if whole else 7,
                                whole,
                                None if whole else 7,
                                n,
                                4 if whole else 1,
                            )
                            for g, n in (("a", 3), ("b", 2), (None, 2))
                            for whole in (False, True)
                        ]


@pytest.mark.parametrize(
    "by", ["g, rollup(kn)", "g, cube(kn)", "grouping sets((g, kn), (g))"]
)
def test_a_def_reads_the_same_subtotal_key_as_its_argument(
    tmp_path: Path, by: str
) -> None:
    head = """def take(a: Text | None) -> Text | None: return a

"""
    body = f"""query q:
    from items
    let kn = "a"
    group by {by}
    select kn, n = count(), level = take(kn), pos = rank() window(order by grouping_id(g), take(kn)), peers = count() window(partition by grouping(g), take(take(kn)))
"""
    root = tmp_path / "inline"
    plain = tmp_path / "plain"
    expanded = body.replace("take(take(kn))", "kn").replace("take(kn)", "kn")
    sql = statement(root, "postgres", head + body)
    assert sql == statement(plain, "postgres", expanded)
    outputs = [
        cli.run("emit-sql", path / "main.pietto", "--dialect", "postgres")
        for path in (root, plain)
    ]
    for output in outputs:
        assert output.code == 0, output.err
    assert outputs[0].text == outputs[1].text
    expected = [
        (key, size, key, rank, 3)
        for size in (3, 2, 2)
        for key, rank in (("a", 1), (None, 4))
    ]
    for query in (sql, outputs[0].text):
        assert sorted(duckdb_rows(query), key=repr) == sorted(expected, key=repr)


@pytest.mark.parametrize(
    ("selected", "value"),
    [
        ("count()", "fit(count())"),
        ("count()", "fit(num)"),
        ("count() + 1", "fit(count()) + 1"),
        ("count(id)", "count(fit(id))"),
    ],
)
def test_equal_def_arguments_fit_the_same_three_column_contract(
    tmp_path: Path, selected: str, value: str
) -> None:
    body = f"""def fit(a: Int) -> Int: return a

query q:
    from items
    group by rollup(g)
    select g, num = {selected}, pos = rank() window(order by {value}, {value})
"""
    root = write(tmp_path, "postgres", body)
    path = root / "contract.json"
    contract = json.loads(path.read_text(encoding="utf-8"))
    contract["environment"].append(
        {"key": "resource_limits", "scope": "statement", "value": {"columns": 3}}
    )
    path.write_text(json.dumps(contract), encoding="utf-8")
    emitted = compile_all_sql(
        root, kind="query", dialect="postgres", emission_contract="contract.json"
    )
    [item] = json.loads(emitted.document)["items"]
    assert item["document"]["status"] == "VERIFIED", item
    sql = item["document"]["sql"]
    assert sql.count("COUNT(") == 1
    if selected == "count()":
        assert sql.count("COUNT(*)") == 1
    plain = body.replace(value, selected)
    assert sql == statement(tmp_path / "plain", "postgres", plain)


def test_repeated_def_sort_keys_do_not_exhaust_postgres_columns(tmp_path: Path) -> None:
    keys = ", ".join(["fit(count())"] * 1663)
    body = f"""def fit(a: Int) -> Int: return a

query q:
    from items
    group by rollup(g)
    select g, n = count(), pos = rank() window(order by {keys})
"""
    root = write(tmp_path, "postgres", body)
    result = cli.run("emit-sql", root / "main.pietto", "--dialect", "postgres")
    assert result.code == 0, result.err
    assert result.text.count("COUNT(*)") == 1
    assert result.text.count('"n" ASC') == 1663


def test_an_offset_range_keeps_its_only_integer_flag(tmp_path: Path) -> None:
    body = """\
query q:
    from items
    group by g
    select g, n = count(), peers = sum(count()) window(order by grouping_id(g) range between 1 preceding and current row)
"""
    for target in ("postgres", "mysql"):
        root = tmp_path / target
        sql = statement(root, target, body)
        run = cli.run("emit-sql", root / "main.pietto", "--dialect", target)
        assert run.code == 0, run.err
        if target == "postgres":
            for query in (sql, run.text):
                assert sorted(row[1:] for row in duckdb_rows(query)) == [
                    (2, 7),
                    (2, 7),
                    (3, 7),
                ]
        two = body.replace(
            "order by grouping_id(g)", "order by grouping_id(g), count()"
        )
        blocked = outcome(root, target, two)
        assert blocked["status"] == "BLOCKED"
        assert "range_frame_key_count_mismatch" in [
            item["subject"]["detail"] for item in blocked["blockers"]
        ]


@pytest.mark.parametrize("flag", ["whole", "grouping(g)", "grouping_id(g) + 1"])
@pytest.mark.parametrize("by", ["g", "grouping sets((g))", "g, rollup(k)", "rollup(g)"])
def test_a_window_that_needs_a_key_keeps_a_flag_that_no_row_totals(
    tmp_path: Path, by: str, flag: str
) -> None:
    """A ranking needs an order, and `count()` of a project a key: the author who takes `rollup`
    away from the last form keeps the windows."""
    body = f"""\
query q:
    from items
    let named = window(partition by {flag})
    group by {by}
    select:
        whole = grouping(g)
        place = rank() window(partition by {flag} order by {flag})
        peers = count() window(partition by {flag})
        same = count() window named(order by {flag})
        n = count()
"""
    expected = {
        "g": [(False, 1, 3, 3)] * 3,
        "grouping sets((g))": [(False, 1, 3, 3)] * 3,
        "g, rollup(k)": [(False, 1, 9, 9)] * 9,
        "rollup(g)": [(False, 1, 3, 3)] * 3 + [(True, 1, 1, 1)],
    }
    sql = {}
    for target in ("postgres", "mysql"):
        root = tmp_path / target
        sql[target] = statement(root, target, body)
        run = cli.run("emit-sql", root / "main.pietto", "--dialect", target)
        assert run.code == 0, run.err
    found = duckdb_rows(sql["postgres"])
    assert sorted(row[:4] for row in found) == expected[by]


def test_a_message_repeats_the_sum_that_the_author_wrote(tmp_path: Path) -> None:
    """Members by their names, not by their values."""
    model = "model items:\n    weight = sum(x)\n    half = weight - 2\n\n"
    twins = "model items:\n    half = sum(x) - 2\n    twin = sum(x) - 2\n\n"
    head = "query q:\n    from items\n    group by rollup(id)\n    select id, "
    for text, shown in (
        (head + "w = sum(sum(x)) window()\n", "sum(sum(x)) window()"),
        (model + head + "w = avg(weight) window()\n", "avg(weight) window()"),
        (
            model + head + "w = sum(half + weight) window()\n",
            "sum(half + weight) window()",
        ),
        (twins + head + "twin, w = sum(half) window()\n", "sum(half) window()"),
        (twins + head + "half, w = avg(twin) window()\n", "avg(twin) window()"),
        (
            twins + head + "u = twin + 1, w = sum(half + 1) window()\n",
            "sum(half + 1) window()",
        ),
        (
            twins + head + "u = half + 1, w = avg(twin + 1) window()\n",
            "avg(twin + 1) window()",
        ),
        (
            twins + head + "u = twin + 1, w = count(items.half + 1) window()\n",
            "count(items.half + 1) window()",
        ),
        (
            twins
            + head
            + "u = rank() window(order by twin), w = count(items.half) window()\n",
            "count(items.half) window()",
        ),
    ):
        root = write(tmp_path, "postgres", text)
        run = cli.run("check", "--project", root, "--format", "json")
        [message] = [item["message"] for item in run.json["diagnostics"]]
        assert message.startswith(f"`{shown}` adds rows of 2 grouping sets")


@pytest.mark.parametrize(
    ("name", "term", "shown"),
    [
        ("half", ' + len("$")', "sum(...) window(...)"),
        ("half", ' + len("a")', 'sum(half + len("a")) window()'),
        ("h" * 2000, "", "sum(...) window(...)"),
        ("h" * 2001, "", "sum(...) window(...)"),
    ],
    ids=["dollar", "printable", "at-limit", "over-limit"],
)
def test_unprintable_window_argument_never_names_a_shared_measure(
    tmp_path: Path, name: str, term: str, shown: str
) -> None:
    twin = name + term if term else "sum(x) - 2"
    text = f"""\
model items:
    {name} = sum(x) - 2
    twin = {twin}

query q:
    from items
    group by rollup(id)
    select id, twin, w = sum({name}{term}) window()
"""
    root = write(tmp_path, "postgres", text)
    run = cli.run("check", "--project", root, "--format", "json")
    [diagnostic] = run.json["diagnostics"]
    assert diagnostic["code"] == "PIE-S2333"
    assert diagnostic["message"].startswith(f"`{shown}` adds rows of 2 grouping sets")


@pytest.mark.parametrize(
    ("clauses", "code"),
    [
        (
            "group by g\n    select g, n = count()\n    order by grouping(g) + 2",
            "PIE-S2321",
        ),
        (
            "group by g\n    select g, n = count(), "
            "w = rank() window(order by grouping_id(g), grouping(g) + 2)",
            "PIE-S2105",
        ),
        (
            "group by g\n    select g, n = count(), "
            'w = rank() window(partition by grouping_id(g) + "t" order by grouping_id(g))',
            "PIE-S2105",
        ),
        (
            "let s = window(order by grouping_id(g))\n    group by g\n"
            "    select g, n = count(), w = rank() window s(order by grouping_id(g))",
            "PIE-S2113",
        ),
        (
            "let s = window(partition by grouping(g))\n"
            "    let more = window s(partition by g)\n    group by g\n"
            "    select g, n = count(), w = count() window more",
            "PIE-S2113",
        ),
        ("group by rollup(g)\n    select g, all_g = grouping(g), n = count()", None),
        ("group by rollup(g)\n    select g, n = count()", "PIE-S2393"),
        ("group by rollup(id)\n    select id, n = count()", None),
        (
            'group by rollup(g)\n    select label = coalesce(g, "all"), n = count()',
            "PIE-S2390",
        ),
        ("group by g, rollup(g, k)\n    select g, n = count()", "PIE-S2317"),
        ("group by g\n    select g, f = grouping(k), n = count()", "PIE-S2117"),
        (
            "where grouping(g)\n    group by rollup(g)\n    select n = count()",
            "PIE-S2117",
        ),
        ("group by rollup(g)\n    select g, f = grouping(g)", "PIE-S2320"),
    ],
)
def test_a_project_checks_what_a_file_checks(
    tmp_path: Path, clauses: str, code: str | None
) -> None:
    root = write(tmp_path, "postgres", f"query q:\n    from items\n    {clauses}\n")
    ran = {
        "project": cli.run("check", "--project", root, "--format", "json"),
        "file": cli.run("check", root / "main.pietto", "--format", "json"),
    }
    found = {
        mode: [(item["code"], item["message"]) for item in run.json["diagnostics"]]
        for mode, run in ran.items()
    }
    assert [code for code, _ in found["project"]] == ([code] if code else [])
    assert found["project"] == found["file"]


def test_a_key_that_a_row_totals_is_followed_into_another_module(
    tmp_path: Path,
) -> None:
    source = projects.source("postgres", "groups.pietto", "items", FIELDS)
    connector = projects.CONNECTORS["postgres"].format("items")
    groups = f"""\
export table groups

{DECLARATIONS.format(connector=connector)}table groups:
    from items
    group by rollup(g)
    select label = g, all_g = grouping(g), n = count()
"""
    main = """\
from "groups.pietto" import table groups as parts

query q:
    from parts
    select shown = {}
"""
    root = projects.write(
        tmp_path, {"groups.pietto": groups}, projects.contract("postgres", source)
    )
    found = {}
    for value in ('coalesce(label, "?")', '"All" if all_g else coalesce(label, "?")'):
        (root / "main.pietto").write_text(main.format(value), encoding="utf-8")
        result = cli.run("check", "--project", root, "--format", "json")
        found[value] = [
            (item["code"], item["message"]) for item in result.json["diagnostics"]
        ]
    [(code, message)] = found['coalesce(label, "?")']
    assert code == "PIE-S2390"
    assert "groups totals g" in message and "test `all_g`" in message
    assert found['"All" if all_g else coalesce(label, "?")'] == []


@pytest.mark.parametrize(
    ("body", "why"),
    [
        (
            "table others:\n    from items\n    select id, k\n\nquery q:\n    let near:\n"
            "        capture items\n        from others\n        where others.k == items.k\n"
            "        select id\n        order by id\n        limit 1\n    from items\n"
            "    let n = near\n    left join n on True\n    group by rollup(items.g)\n"
            "    select g = items.g, all_g = grouping(items.g), n = count()\n",
            "only the query itself can read a relation `let` with `capture`",
        ),
        (
            "query q:\n    from items\n    let last = items\n    asof left join last on "
            "last.g == items.g and last.id < items.id\n    group by rollup(items.k)\n"
            "    select k = items.k, all_k = grouping(items.k), n = count()\n",
            "takes an asof JOIN",
        ),
    ],
)
def test_several_sets_stand_beside_nothing_that_only_the_query_holds(
    tmp_path: Path, body: str, why: str
) -> None:
    root = write(tmp_path, "postgres", body)
    result = cli.run("check", "--project", root, "--format", "json")
    messages = [
        item["message"]
        for item in result.json["diagnostics"]
        if item["code"] == "PIE-S2103"
    ]
    assert len(messages) == 1, result.json
    assert messages[0].startswith(
        "Several grouping sets need a query of their own, and"
    )
    assert why in messages[0]


TOTALS = """\
table totals:
    from items
    group by rollup(g)
    select g, all_g = grouping(g), n = count(), s = sum(x)

query q:
    from totals
    {reader}
"""


@pytest.mark.parametrize(
    ("reader", "accepted"),
    [
        ("select s = sum(s)", False),
        ("where not all_g\n    select s = sum(s)", True),
        ("where all_g\n    select s = sum(s)", True),
        ("group by all_g\n    select all_g, s = sum(s)", True),
        ("select most = max(s), n = count()", True),
        ("select g, n\n    order by g\n    limit 2", False),
        ("select g, n\n    order by all_g, g\n    limit 2", True),
    ],
)
def test_a_reader_takes_the_rows_of_one_set(
    tmp_path: Path, reader: str, accepted: bool
) -> None:
    root = write(tmp_path, "postgres", TOTALS.format(reader=reader))
    result = cli.run("check", "--project", root, "--format", "json")
    errors = [
        item for item in result.json["diagnostics"] if item["severity"] == "error"
    ]
    assert (errors == []) == accepted, errors


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize(
    "form",
    # `id` is never None in the table, and None in a total.
    [
        "rollup(g, k)",
        "cube(g, k)",
        "g, rollup(k)",
        "g, k, rollup(id)",
        "rollup(id, g, k)",
    ],
)
def test_the_live_route_compiles_the_same_statement(
    tmp_path: Path, form: str, target: str
) -> None:
    """The compiled records carry the sets: a page built from them has the SQL of the plan."""
    body = f"query q:\n    from items\n    group by {form}\n    {ALL}\n"
    expected = statement(tmp_path, target, body)
    compiled = compile_query(
        tmp_path,
        module="main.pietto",
        kind="query",
        name="q",
        dialect=target,
        emission_contract="contract.json",
    )
    assert compiled.emission is not None
    assert json.loads(compiled.emission)["sql"] == expected


TESTS = "every = all(o.f > 0 for o in group), some = any(o.f > 0 for o in group), many = sum(1 for o in group if o.f > 0)"
OTHER = (
    "from items\n    let other = items\n    {kind} join other on other.id == items.k\n"
)


@pytest.mark.parametrize(
    ("body", "targets"),
    [
        # Over no rows `all` is true, `any` is false and a filtered count is 0.
        (
            f"from items\n    group by rollup(g)\n    select g, all_g = grouping(g), {TESTS}",
            "both",
        ),
        # A value that is never None is one in the total of no row.
        (
            "from items\n    group by rollup(g)\n"
            "    select g, all_g = grouping(g), a = first(id, order by id), n = count()",
            "postgres",
        ),
        # A key of a JOIN that is never None is None in its total.
        (
            OTHER.format(kind="inner") + "    group by rollup(items.id, other.g)\n"
            "    select a = items.id, b = other.g, l = grouping_id(items.id, other.g), n = count()",
            "both",
        ),
    ],
    ids=["tests", "first", "join key"],
)
def test_what_is_never_none_in_the_rows_can_be_in_a_total(
    tmp_path: Path, body: str, targets: str
) -> None:
    for target in ("postgres", "mysql") if targets == "both" else (targets,):
        text = f"query q:\n    {body}\n"
        sql = statement(tmp_path / target, target, text)
        query = compile_query(
            tmp_path / target,
            module="main.pietto",
            kind="query",
            name="q",
            dialect=target,
            emission_contract="contract.json",
        )
        assert query.emission is not None
        assert json.loads(query.emission)["sql"] == sql


@pytest.mark.parametrize(
    ("form", "tested", "rows"),
    [
        ("rollup(items.id)", "exists", [(1, 1), (2, 1), (4, 1), (6, 1)]),
        ("grouping sets((items.id), ())", "not exists", [(None, 4)]),
        ("items.id", "not exists", []),
    ],
)
def test_a_let_captures_a_key_of_a_join_that_a_total_lacks(
    tmp_path: Path, form: str, tested: str, rows: list[Row]
) -> None:
    """The key is never None in the rows of the JOIN, whose groups are known only later."""
    body = f"""\
query q:
    let totals:
        from items
        let other = items
        inner join other on other.id == items.k
        group by {form}
        select key = items.id, n = count()
    let named:
        capture totals
        from items
        where items.id == totals.key
        select g
    from totals
    where {tested} named
    select key, n
"""
    found = duckdb_rows(statement(tmp_path, "postgres", body))
    assert sorted(found, key=repr) == rows


def test_a_key_that_a_left_join_misses_is_no_total(tmp_path: Path) -> None:
    """`z` is never None in `other`, and is where the JOIN finds no row."""
    body = """\
table named:
    from items
    where g is not None
    select id, name = coalesce(g, "-")

query q:
    from items
    left join named on named.id == items.k
    let z = lower(named.name)
    group by rollup(z)
    select label = coalesce(z, "all"), n = count()
"""
    root = write(tmp_path, "postgres", body)
    for where in (("--project", root), (root / "main.pietto",)):
        run = cli.run("check", *where, "--format", "json")
        assert [item["code"] for item in run.json["diagnostics"]] == ["PIE-S2390"]


def test_each_select_of_mysql_binds_its_own_parameters(tmp_path: Path) -> None:
    body = """\
query q(least: Int):
    from items
    where x > least
    group by cube(g, k)
    select g, k, f = grouping_id(g, k), s = sum(x + least)
"""
    root = write(tmp_path, "mysql", body)
    contract = json.loads((root / "contract.json").read_text(encoding="utf-8"))
    protocol = {"key": "parameter_protocol", "scope": "statement"}
    contract["environment"].append(protocol | {"value": "mysql_prepared"})
    (root / "contract.json").write_text(json.dumps(contract), encoding="utf-8")
    emitted = compile_all_sql(
        root, kind="query", dialect="mysql", emission_contract="contract.json"
    )
    [item] = json.loads(emitted.document)["items"]
    assert item["document"]["status"] == "VERIFIED", item
    sql = item["document"]["sql"]
    # One in the WHERE below, and one in each of the two rollups.
    assert sql.count("?") == 3
    compiled = compile_query(
        tmp_path,
        module="main.pietto",
        kind="query",
        name="q",
        dialect="mysql",
        emission_contract="contract.json",
    )
    assert compiled.emission is not None
    assert json.loads(compiled.emission)["sql"] == sql


def test_the_lineage_of_a_flag_reads_no_field(tmp_path: Path) -> None:
    """It says which keys a row totals; the keys themselves are rows of the lineage."""
    body = """\
query q:
    from items
    group by g, rollup(k)
    select g, all_k = grouping(k), all_g = grouping(g), n = count()
"""
    root = write(tmp_path, "postgres", body)
    project = cli.run("explain", "--lineage", "--project", root)
    file = cli.run("explain", "--lineage", root / "main.pietto")
    for flag in ("all_k", "all_g"):
        assert f"  {flag} <- aggregate(grouping)\n" in project.text
        assert f"  {flag} <- aggregate(grouping)\n" in file.text


NAMED = """\
query q:
    from items
    group by rollup(g, k)
    select:
        g
        key = k
        no_k = grouping(k)
        label = "all" if grouping(g) else "one"
        level = grouping_id(g, k)
        n = count()

query plain:
    from items
    group by g
    select g, n = count()

query above:
    from q
    where not no_k
    select g, key, n
"""
SETS = {
    "keys": ["g", "k"],
    "sets": [["g", "k"], ["g"], []],
    "outputs": [
        {"output": "g", "function": None, "keys": ["g"]},
        {"output": "key", "function": None, "keys": ["k"]},
        {"output": "no_k", "function": "grouping", "keys": ["k"]},
        {"output": "level", "function": "grouping_id", "keys": ["g", "k"]},
    ],
}


@pytest.mark.parametrize("target", projects.TARGETS)
def test_the_documents_name_the_sets_and_the_flags(tmp_path: Path, target: str) -> None:
    assert outcome(tmp_path, target, NAMED)["grouping_sets"] == SETS
    for name in ("plain", "above"):
        assert "grouping_sets" not in outcome(tmp_path, target, NAMED, name)
    options = ["--project=.", "--module=main.pietto", "--kind=query", "--name=q"]
    options += [f"--dialect={target}", "--emission-contract=contract.json"]
    text = cli.run("emit-sql", *options, "--format=text", cwd=tmp_path).text
    lines = [line for line in text.splitlines() if line.startswith("grouping_sets")]
    assert [json.loads(line.partition(": ")[2]) for line in lines] == [SETS]
    report = cli.run("capabilities", *options, "--format=json", cwd=tmp_path)
    assert report.json["sql_emission"]["grouping_sets"] == SETS


@pytest.mark.parametrize("target", projects.TARGETS)
def test_a_local_binding_cannot_hide_the_sets_of_a_later_query(
    tmp_path: Path, target: str
) -> None:
    """Follow the selected query and its private stage under the window."""
    body = """\
query days:
    from generate_series(1, 3, 1) as q
    select day = q

query q:
    from items
    group by rollup(g, k)
    select g, key = k, no_k = grouping(k), level = grouping_id(g, k), place = rank() window(order by count() desc)
"""
    document = outcome(tmp_path, target, body)
    assert document["status"] == "VERIFIED", document
    assert document["grouping_sets"] == SETS


def test_a_query_can_have_the_name_of_its_table_function_binding(
    tmp_path: Path,
) -> None:
    body = """\
query stock:
    from generate_series(3, 7, 2) as stock
    group by cube(stock)
    select n = count(), whole = grouping(stock), day = stock
"""
    write(tmp_path, "postgres", body)
    options = ["--project=.", "--emission-contract=contract.json", "--kind=query"]
    options += ["--module=main.pietto", "--name=stock"]
    report = cli.run(
        "capabilities", *options, "--dialect=postgres", "--format=json", cwd=tmp_path
    )
    assert report.json["sql_emission"]["grouping_sets"]["sets"] == [["stock"], []]
    cube = cli.run("export-cube", *options, cwd=tmp_path)
    assert cube.code == 0, cube
    assert "sets: [['stock'], []]" in cube.text
    dbt = cli.run("export-dbt", *options, "--prefix=shop", "--output=out", cwd=tmp_path)
    assert dbt.code == 0, dbt
    models = (tmp_path / "out/models/_pietto_models.yml").read_text(encoding="utf-8")
    assert 'sets: [["stock"], []]' in models


@pytest.mark.parametrize("target", projects.TARGETS)
def test_only_several_expanded_sets_get_a_member(tmp_path: Path, target: str) -> None:
    body = """\
query q:
    from items
    group by grouping sets((k)), id
    select k, id, n = count()
"""
    single = outcome(tmp_path, target, body)
    assert single["status"] == "VERIFIED", single
    assert "grouping_sets" not in single
    several = outcome(tmp_path, target, body.replace("((k))", "((k), ())"))
    assert several["grouping_sets"]["sets"] == [["k", "id"], ["id"]]


@pytest.mark.parametrize(
    ("selection", "tail", "total"),
    [
        ("distinct n = count(), k, x", "", 2),
        ("n = count(), k, x", "having grouping(k)", 4),
        (
            "n = count(), k, x, level = grouping_id(k, x)",
            "order by level, k, x\n    limit 1",
            2,
        ),
        (
            "n = count(), k, x, level = grouping_id(k, x)",
            "order by level, k, x\n    limit 0",
            0,
        ),
    ],
)
def test_export_describes_grouping_before_rows_are_removed(
    tmp_path: Path, selection: str, tail: str, total: int
) -> None:
    """Four sets over two rows can yield a final sum of counts below eight."""
    body = f"""\
query q:
    from items
    group by cube(k, x)
    select {selection}
    {tail}
"""
    sql = statement(tmp_path, "postgres", body)
    rows = duckdb_rows(sql, ((1, None, None, None), (2, None, None, None)))
    assert sum(row[0] for row in rows) == total
    options = ["--project=.", "--emission-contract=contract.json", "--kind=query"]
    cube = cli.run("export-cube", *options, cwd=tmp_path)
    assert cube.code == 0, cube
    dbt = cli.run("export-dbt", *options, "--prefix=shop", "--output=out", cwd=tmp_path)
    assert dbt.code == 0, dbt
    models = (tmp_path / "out/models/_pietto_models.yml").read_text(encoding="utf-8")
    for text in (cube.text, models):
        assert (
            "At grouping time each input row contributes once to each of 4 grouping sets."
            in text
        )
        assert (
            "HAVING, QUALIFY, DISTINCT and LIMIT can remove rows from the result."
            in text
        )


def test_an_export_says_that_a_model_has_subtotals(tmp_path: Path) -> None:
    """Without a later filter, summing the counts would count each row three times."""
    write(tmp_path, "postgres", NAMED)
    options = ["--project=.", "--emission-contract=contract.json", "--kind=query"]
    result = cli.run("export-cube", *options, cwd=tmp_path)
    assert result.code == 0, result
    cube, _, others = result.text.partition("  - name: 'plain'")
    sentence = (
        "At grouping time each input row contributes once to each of 3 grouping sets. "
        "HAVING, QUALIFY, DISTINCT and LIMIT can remove rows from the result."
    )
    assert f"    description: '{sentence}'\n" in cube
    assert (
        "        grouping_sets:\n"
        "          keys: ['g', 'k']\n"
        "          sets: [['g', 'k'], ['g'], []]\n"
        "          flags:\n"
        "            - column: 'no_k'\n"
        "              function: 'grouping'\n"
        "              keys: ['k']\n"
        "            - column: 'level'\n"
        "              function: 'grouping_id'\n"
        "              keys: ['g', 'k']\n"
    ) in cube
    assert others and "grouping" not in others
    options += ["--prefix=shop", "--output=out", "--model-checks"]
    result = cli.run("export-dbt", *options, cwd=tmp_path)
    assert result.code == 0, result
    models = (tmp_path / "out/models/_pietto_models.yml").read_text(encoding="utf-8")
    query, _, others = models.partition('  - name: "shop_plain"')
    assert f'    description: "{sentence}"\n' in query
    assert '            sets: [["g", "k"], ["g"], []]\n' in query
    assert others and "grouping" not in others


def test_an_export_gives_a_totalled_key_no_check(tmp_path: Path) -> None:
    """A key of the rows is never None and unique in one set; in the total it is None."""
    options = ["--project=.", "--emission-contract=contract.json", "--kind=query"]
    options += ["--prefix=shop", "--model-checks"]
    found = {}
    for form in ("id", "rollup(id)"):
        body = f"query q:\n    from items\n    group by {form}\n    select id, n = count()\n"
        root = write(tmp_path / str(len(found)), "postgres", body)
        result = cli.run("export-dbt", *options, "--output=out", cwd=root)
        assert result.code == 0, result
        models = (root / "out/models/_pietto_models.yml").read_text(encoding="utf-8")
        column = models.partition('- name: "id"')[2].partition('- name: "n"')[0]
        found[form] = [check in column for check in ("not_null", "unique")]
    assert found == {"id": [True, True], "rollup(id)": [False, False]}


@pytest.mark.parametrize("groups", ["rollup(x)", "grouping sets((x), ())", "cube(x)"])
@pytest.mark.parametrize("value", ["j0.v", "coalesce(j0.v, 0)"])
def test_mysql_keeps_subtotals_before_both_outer_joins(
    tmp_path: Path, groups: str, value: str
) -> None:
    sql = statement(
        tmp_path,
        "mysql",
        f"""\
table s0:
    from items
    select x = k, v = x

table s1:
    from s0
    group by {groups}
    select x, v = min(v)

table b0:
    from items
    let j0 = s1
    left join j0 on j0.v > 0
    select x = items.k, d = {value}

table b1:
    from items
    let j1 = b0
    left join j1 on j1.x == items.id
    select distinct x = items.id, d = j1.d

table r5:
    from b1
    select d, z = 1000 % d

query q:
    from r5
    where z is not None
    select z
""",
    )
    # The subtotal itself can have a LEFT JOIN to supply the total of an empty input.
    before, join, _ = sql.partition(" LEFT JOIN `p")
    assert join and " LIMIT 18446744073709551615)" in before


@pytest.mark.parametrize("by", ["g, kn, rollup(k)", "g, rollup(kn)"])
def test_a_text_window_key_reads_the_let_after_grouping(
    tmp_path: Path, by: str
) -> None:
    value = 'kn if not grouping(g) else "total"'
    body = f"""\
query q:
    from items
    let kn = "c"
    let named = window(order by grouping_id(g), {value})
    group by {by}
    select:
        level = {value}
        n = count()
        pos = rank() window named
        peers = count() window(partition by grouping_id(g), level)
"""
    expected: list[Row] = (
        [("c", 1, 9)] * 9
        if by == "g, kn, rollup(k)"
        else [("c", 1, 3), (None, 4, 3)] * 3
    )
    for target in ("postgres", "mysql"):
        root = tmp_path / target
        sql = statement(root, target, body)
        run = cli.run("emit-sql", root / "main.pietto", "--dialect", target)
        assert run.code == 0, run.err
        if target == "postgres":
            for query in (sql, run.text):
                found = [(v, rank, peers) for v, _, rank, peers in duckdb_rows(query)]
                assert sorted(found, key=repr) == sorted(expected, key=repr)


@pytest.mark.parametrize(
    ("first", "second", "apart"),
    [("a", "A", True), ("é", "e\u0301", True), ("a", "b", False)],
)
@pytest.mark.parametrize(
    "window",
    [
        "rank() window(order by grouping_id(g), {})",
        "count() window(partition by grouping(g), {})",
    ],
)
def test_mysql_keeps_constant_text_keys_apart_in_a_rollup_before_a_window(
    tmp_path: Path, first: str, second: str, apart: bool, window: str
) -> None:
    """Merging the two items repeats subtotal rows under a case-insensitive connection."""
    call = window.format('kn if not grouping(g) else "X"')
    body = f"""\
query q:
    from items
    let kn = "{first}"
    let jn = "{second}"
    group by g, kn, jn, rollup(k)
    select n = count(), w = {call}
"""
    root = write(tmp_path, "mysql", body)
    run = cli.run("emit-sql", root / "main.pietto", "--dialect", "mysql")
    assert run.code == 0, run.err
    mask, _, keys = run.text.partition("GROUP BY")
    for part in (mask.rpartition("GROUPING(")[2], keys.partition("WITH ROLLUP")[0]):
        for text in (first, second):
            item = f"""JSON_VALUE('["{text}", """ if apart else f"'{text}'"
            assert f"COALESCE({item}" in part, run.text

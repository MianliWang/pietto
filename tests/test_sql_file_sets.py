"""`union`, `intersect` and `except` in one file: columns, types, refusals and SQL."""

from __future__ import annotations

import re
import sqlite3
import subprocess
import sys
from collections import Counter
from contextlib import closing
from itertools import compress, product
from pathlib import Path

import pytest

from _pietto_cli_public import emit_sql
from _pietto_semantic_check import check
from pietto import cli

_SHAPES = """\
shape Sale:
    id: Int
    region: Text
    nation: Text | None
    qty: Int | None
    rate: Float | None
{extra}    sale_key = unique(id)

source sales: Sale = {connector}.table("sales")

"""
_MONEY = "    amount: Decimal(15, 2)\n    fine: Decimal(10, 4) | None\n"
_PADDED = """\
query by_nation:
    from sales
    group by region, nation
    select region, nation, n = count()

query by_region:
    from sales
    group by region
    select region, nation = None, n = count()

query grand:
    from sales
    select region = None, nation = None, n = count()

query report:
    union all by_nation, by_region, grand
"""


def _source(body: str, connector: str = "postgres") -> str:
    extra = "" if connector == "sqlite" else _MONEY
    return _SHAPES.format(connector=connector, extra=extra) + body


def _emitted(tmp_path: Path, body: str, dialect: str, name: str) -> str:
    result = emit_sql(tmp_path, _source(body, dialect), dialect)
    assert (result.code, result.err) == (0, b""), result
    statements = dict(
        part.split("\n", 1) for part in result.text.split("-- ") if part.strip()
    )
    return statements[name].strip().removesuffix(";")


def _found(body: str, connector: str = "postgres") -> list[tuple[str, int, int]]:
    line = _source("", connector).count("\n")
    return [
        (item.code, item.location.line - line, item.location.column)
        for item in check(_source(body, connector)).diagnostics
    ]


_SIDES = """\
query a:
    from sales
    select region, qty

query b:
    from sales
    where id > 3
    select place = region, n = qty

"""


@pytest.mark.parametrize("kind", ("union", "intersect", "except"))
@pytest.mark.parametrize("quantifier", ("all", "distinct"))
def test_postgres_writes_the_operator_over_the_columns_by_place(
    tmp_path: Path, kind: str, quantifier: str
) -> None:
    sql = _emitted(
        tmp_path, f"{_SIDES}query q:\n    {kind} {quantifier} a, b\n", "postgres", "q"
    )
    assert sql.endswith(
        ")\n"
        'SELECT\n    "region" AS "region",\n    "qty" AS "qty"\nFROM "a"\n'
        f"{kind.upper()} {quantifier.upper()}\n"
        'SELECT\n    "place" AS "region",\n    "n" AS "qty"\nFROM "b"'
    )


def test_a_source_is_an_operand_and_a_set_is_read_as_any_relation(
    tmp_path: Path,
) -> None:
    body = (
        "table all_sales:\n    union all sales, sales\n\n"
        "query q:\n    from all_sales\n    where qty > 1\n"
        "    group by region\n    select region, n = count()\n"
    )
    sql = _emitted(tmp_path, body, "postgres", "q")
    assert sql.count('FROM "sales"') == 2
    assert 'WITH "all_sales" AS (' in sql and 'FROM "all_sales"' in sql


@pytest.mark.parametrize(
    ("rows", "marker", "copies"),
    [
        ("union all a, b", "__pietto_row", 2),
        ("intersect distinct b, a", "__pietto_row2", 2),
        ("values(qty: Int | None):\n        2\n        None", "__pietto_row", 1),
        ("values(qty: Int | None)", "__pietto_row", 1),
    ],
)
def test_postgres_outer_join_marks_rows_of_the_set_or_values_only(
    tmp_path: Path, rows: str, marker: str, copies: int
) -> None:
    """An operand may already use the name that the set gives to its marker."""
    body = f"""table a:
    from sales
    select qty, id
table b:
    from sales
    select qty, __pietto_row = id
table u:
    {rows}
table j:
    from sales
    left join u on sales.id == u.qty and u.qty > 1
    select k = u.qty
table f:
    from j
    select t = k + 1
query q:
    from f
    where t > 0
    select t
"""
    sql = _emitted(tmp_path, body, "postgres", "q")
    operands, _, rest = sql.partition('"u" AS (')
    assert '1 AS "__pietto_row' not in operands
    assert rest.partition('"j" AS (')[0].count(f'1 AS "{marker}"') == copies
    assert f'"u"."{marker}" IS NULL' in rest
    plain = _emitted(tmp_path, body.replace(" and u.qty > 1", ""), "postgres", "q")
    assert '1 AS "__pietto_row' not in plain


def test_a_None_column_takes_the_type_of_the_other_operands(tmp_path: Path) -> None:
    assert [
        item for item in check(_source(_PADDED)).diagnostics if item.severity == "error"
    ] == []
    sql = _emitted(tmp_path, _PADDED, "postgres", "report")
    assert sql.count('CAST(NULL AS TEXT) AS "nation"') == 2
    assert sql.count('CAST(NULL AS TEXT) AS "region"') == 1


@pytest.mark.parametrize(
    ("first", "second", "digits"),
    (
        # T4: the most digits before the point and the most after it.
        ("amount", "fine", "17, 4"),
        ("fine", "amount", "17, 4"),
        # An Int of 19 digits beside a Decimal, as in a conditional.
        ("amount", "qty", "21, 2"),
    ),
)
def test_a_Decimal_column_holds_every_operand_and_one_of_other_places_is_cast(
    tmp_path: Path, first: str, second: str, digits: str
) -> None:
    body = (
        f"query a:\n    from sales\n    select v = {first}\n\n"
        f"query b:\n    from sales\n    select v = {second}\n\n"
        "query q:\n    union all a, b\n"
    )
    sql = _emitted(tmp_path, body, "postgres", "q").rsplit(")\n", 1)[1]
    assert sql.count(f'CAST("v" AS pg_catalog.numeric({digits})) AS "v"') == 1


def test_postgres_casts_an_operation_where_the_set_shows_its_type(
    tmp_path: Path,
) -> None:
    body = (
        "table a:\n    from sales\n    select v = amount * fine, w = amount + fine\n\n"
        "table b:\n    from sales\n    select v = amount, w = fine\n\n"
        "table r:\n    union all a, b\n\n"
        "query {name}:\n    from r\n    {read}\n"
    )
    computed = {}
    for name, read in (("shown", "select v"), ("counted", "select n = count()")):
        text = body.format(name=name, read=read)
        sql = _emitted(tmp_path, text, "postgres", name)
        computed[name] = [
            f'CAST("amount" {operator} "fine"' in sql for operator in ("*", "+")
        ]
    computed["set"] = [
        f'CAST("amount" {operator} "fine"' in _emitted(tmp_path, text, "postgres", "r")
        for operator in ("*", "+")
    ]
    assert computed == {
        "shown": [True, False],
        "counted": [False, False],
        "set": [True, True],
    }


_ALIASES = """\
type Email = Text
type Money = Decimal(12, 3)
type Number = Int

shape Person:
    mail: Email
    paid: Money
    count: Number
    owed: Decimal(10, 2)

source here: Person = {0}.table("here")
source there: Person = {0}.table("there")

query a:
    from here
    select v = {1}

query b:
    from there
    select v = {2}

query q:
    {3} a, b
"""


@pytest.mark.parametrize(
    "form",
    (
        "union distinct",
        "intersect distinct",
        "intersect all",
        "except distinct",
        "except all",
    ),
)
def test_a_renamed_column_of_a_type_alias_is_a_value_of_its_type(
    tmp_path: Path, form: str
) -> None:
    """MySQL compares a Text without its COLLATE by the collation of the column."""

    def sql(dialect: str, one: str, other: str) -> str:
        text = _ALIASES.format(dialect, one, other, form)
        result = emit_sql(tmp_path, text, dialect)
        assert (result.code, result.err) == (0, b""), result
        return result.text.split("-- q\n")[1]

    assert (
        sql("mysql", "mail", "mail").count("`v` COLLATE utf8mb4_0900_bin AS `v`") == 2
    )
    # The columns of a source, and of a source beside a query.
    more = "query more:\n    from there\n    select mail, paid, count, owed\n\n"
    for operands in ("here, there", "here, more"):
        text = _ALIASES.format("mysql", "mail", "mail", form)
        text = text.replace("query q:", f"{more}query q:").replace(
            "a, b\n", f"{operands}\n"
        )
        result = emit_sql(tmp_path, text, "mysql")
        assert (result.code, result.err) == (0, b""), result
        own = result.text.split("-- q\n")[1]
        assert own.count("`mail` COLLATE utf8mb4_0900_bin AS `mail`") == 2
        assert own.count("`count` + 0 AS `count`") == 2
        assert "CAST(" not in own
    for dialect, cast in (
        ("mysql", "AS DECIMAL("),
        ("postgres", "AS pg_catalog.numeric("),
    ):
        assert cast not in sql(dialect, "paid", "paid")
        for one, other in (("count", "paid"), ("owed", "paid"), ("owed", "count")):
            assert sql(dialect, one, other).count(cast) == 1, (dialect, one, other)


def test_a_Decimal_without_digits_keeps_its_places_and_is_refused_on_mysql(
    tmp_path: Path,
) -> None:
    """The column of a UNION on MySQL cuts a value that it does not hold."""

    shape = "shape Sale:\n    id: Int\n    amount: Decimal\n    fee: Decimal(10, 2)\n\n"
    source = 'source {0}: Sale = {1}.table("{0}")\n\n'
    head = shape + source.format("jan", "{0}") + source.format("feb", "{0}")
    body = "query {}:\n    from {}\n    select v = {}\n\n"
    mixed = "".join(
        body.format(name, "jan", value)
        for name, value in (
            ("a", "None"),
            ("b", "None"),
            ("c", "amount"),
            ("d", "fee"),
            ("e", "id"),
        )
    )
    for form in ("union all", "union distinct", "intersect all"):
        for text in (
            "query q:\n    {} jan, feb\n",
            mixed + "query q:\n    {} a, b, c, d, e\n",
        ):
            text = head + text.format(form)
            result = emit_sql(tmp_path, text.replace("{0}", "postgres"), "postgres")
            assert (result.code, result.err) == (0, b""), result
            sql = result.text.split("-- q\n")[1]
            assert sql.count("CAST(") == sql.count("CAST(NULL AS pg_catalog.numeric)")
            result = emit_sql(tmp_path, text.replace("{0}", "mysql"), "mysql")
            assert result.code == 1
            assert b"declare the field that it reads as Decimal(p, s)" in result.err


def test_a_set_of_one_relation_twice_needs_no_cast(tmp_path: Path) -> None:
    body = (
        "query a:\n    from sales\n    group by region\n"
        "    select region, total = sum(amount)\n\nquery q:\n    union all a, a\n"
    )
    sql = _emitted(tmp_path, body, "postgres", "q").rsplit("\n)\n", 1)[1]
    assert "CAST" not in sql and sql.count('FROM "a"') == 2


@pytest.mark.parametrize(
    ("one", "other", "code"),
    (
        ("v = qty", "v = rate", "PIE-S2343"),
        ("v = region", "v = qty", "PIE-S2343"),
        ("v = None", "v = None", "PIE-S2343"),
        ("v = qty", "v = qty, w = id", "PIE-S2342"),
    ),
)
def test_operands_that_no_conditional_would_join_are_refused_at_their_place(
    one: str, other: str, code: str
) -> None:
    body = (
        f"query a:\n    from sales\n    select {one}\n\n"
        f"query b:\n    from sales\n    select {other}\n\n"
        "query q:\n    union all a, b\n"
    )
    found = [item for item in _found(body) if item[0].startswith("PIE-S234")]
    place = {"v = None": (10, 15), "v = qty, w = id": (10, 5)}.get(other, (10, 18))
    assert found == [(code, *place)]


@pytest.mark.parametrize("connector", ("sqlite", "postgres"))
def test_an_operand_with_one_more_none_is_refused_for_its_width(connector: str) -> None:
    body = (
        "table first:\n    from sales\n    select id, region, extra = None\n\n"
        "table second:\n    from sales\n    select {}\n\n"
        "table both:\n    union all {}\n\n"
        "table read:\n    from both\n    select {}\n"
    )

    def errors(*parts: str) -> list[tuple[str, str]]:
        found = check(_source(body.format(*parts), connector)).diagnostics
        return [(item.code, item.message) for item in found if item.severity == "error"]

    for operands, widths in (("first, second", "3, 2"), ("second, first", "2, 3")):
        assert errors("id, region", operands, "id") == [
            ("PIE-S2342", f"Set operand widths differ: ({widths}).")
        ]
    assert errors("id, region, more = qty", "first, second", "id, extra") == []


def _refusal(body: str) -> str:
    (found,) = [
        item for item in check(_source(body)).diagnostics if item.severity == "error"
    ]
    return found.message


@pytest.mark.parametrize(
    ("one", "other", "converted"),
    (
        ("qty", "rate", ("Float(qty)", "rate")),
        ("rate", "amount", ("rate", "Float(amount)")),
        ("region", "qty", ("region", "Text(qty)")),
        # `Text(...)` takes an Int alone, and nothing makes a number of a Text.
        ("amount", "region", None),
        ("rate", "region", None),
    ),
)
def test_a_refused_type_names_the_conversion_that_gives_it(
    one: str, other: str, converted: tuple[str, str] | None
) -> None:
    body = (
        "query a:\n    from sales\n    select v = {}\n\n"
        "query b:\n    from sales\n    select w = {}\n\n"
        "query q:\n    union all a, b\n"
    )
    _, _, way = _refusal(body.format(one, other)).partition("; ")
    if converted is None:
        assert way == ""
        return
    operand = 1 if converted[1] == other else 2
    name, call = " vw"[operand], converted[operand - 1].split("(")[0]
    assert way == (
        f"convert the value of `{name}` in operand {operand}, `{name} = {call}(...)`"
    )
    assert _found(body.format(*converted)) == []


def test_every_operand_needs_a_name_for_each_output() -> None:
    a = "query a:\n    from sales\n    select id, more = id + 1\n\n"
    b = "query b:\n    from sales\n    select id, id + 1\n\n"
    for operands, operand in (("a, b", 2), ("b, a", 1)):
        assert _refusal(f"{a}{b}query q:\n    union all {operands}\n") == (
            f"Set operand {operand}, field 2 has no name; write `name = ...` for that output"
        )


def test_a_set_needs_its_quantifier_and_two_operands_and_names_that_exist() -> None:
    operand = "query a:\n    from sales\n    select id\n\n"
    assert _found(f"{operand}query q:\n    union a, a\n") == [("PIE-S2341", 6, 5)]
    block = f"{operand}query q:\n    union all:\n        from a\n"
    assert _found(block) == [("PIE-S2341", 6, 5)]
    assert _found(f"{operand}query q:\n    union all a, gone\n") == [
        ("PIE-S2301", 6, 18)
    ]


def test_a_JOIN_reads_a_set_unless_an_operand_has_no_shape() -> None:
    body = (
        "table both:\n    union all {operands}\n\n"
        "query q:\n    from both\n    inner join sales on both.id == sales.id\n"
        "    select id = both.id\n"
    )
    assert _found(body.format(operands="sales, sales")) == []
    bare = 'source bare = postgres.table("bare")\n\n'
    codes = [code for code, *_ in _found(bare + body.format(operands="sales, bare"))]
    assert "PIE-S2334" in codes


@pytest.mark.parametrize("connector", ("postgres", "mysql"))
def test_a_table_that_a_CTE_would_hide_is_found_behind_an_operand(
    connector: str,
) -> None:
    """Only PostgreSQL has the rule, so the operands also tell the file's engine."""

    body = (
        f'source raw: Sale = {connector}.table("a")\n\n'
        "query a:\n    from sales\n    select id\n\n"
        "query b:\n    from raw\n    select id\n\n"
        "table both:\n    union all a, b\n\n"
        "query q:\n    from both\n    select id\n"
    )
    found = [(code, line) for code, line, _ in _found(body, connector)]
    expected = [("PIE-S2385", 11), ("PIE-S2385", 14)]
    assert found == (expected if connector == "postgres" else [])


def test_a_None_column_of_one_operand_has_the_type_of_the_others(
    tmp_path: Path,
) -> None:
    body = (
        "query a:\n    from sales\n    select region, nation = None\n\n"
        "query b:\n    from sales\n    select region, nation\n\n"
        "query q:\n    union all a, b\n"
    )
    assert _found(body) == []
    sql = _emitted(tmp_path, body, "postgres", "q")
    assert sql.count('CAST(NULL AS TEXT) AS "nation"') == 1
    assert "NULL AS `nation`" in _emitted(tmp_path, body, "sqlite", "q")


def test_a_column_without_a_type_says_why() -> None:
    a = "query a:\n    from sales\n    select x = None\n\n"
    b = "query b:\n    from {}\n    select {}\n\n"
    reasons = {
        "is None in every operand": a + "query q:\n    union all a, a\n",
        "the type of `x` is not known": (
            a
            + b.format("a", "x")
            + "query q:\n    union all b, sales_x\n\n"
            + "query sales_x:\n    from sales\n    select region\n"
        ),
    }
    for reason, body in reasons.items():
        (found,) = [
            item
            for item in check(_source(body)).diagnostics
            if item.severity == "error"
        ]
        assert found.code == "PIE-S2343" and reason in found.message


def test_values_without_equality_stand_in_a_union_all_alone() -> None:
    body = (
        "enum Status:\n    open\n    closed\n\n"
        "shape Case:\n    status: Status\n    note: Json | None\n\n"
        'source cases: Case = postgres.table("cases")\n\n'
        "query q:\n    {} cases, cases\n"
    )
    assert _found(body.format("union all")) == []
    for form in ("union distinct", "intersect all", "except distinct"):
        found = _found(body.format(form))
        assert [code for code, *_ in found] == ["PIE-S2344"] * 2, form


def test_a_union_all_hands_on_what_no_target_compares(tmp_path: Path) -> None:
    text = (
        "shape Visit:\n    scan: Bytes | None\n\n"
        'source visits: Visit = {}.table("visits")\n\n'
        "query q:\n    union all visits, visits\n"
    )
    for target in ("postgres", "sqlite"):
        result = emit_sql(tmp_path, text.format(target), target)
        assert (result.code, result.err) == (0, b""), result
        assert result.text.count("UNION ALL") == 1


@pytest.mark.parametrize(
    ("value", "kind"),
    (
        ("left - came", "BIGINT"),
        ("scan", "BYTEA"),
        ("fare", "pg_catalog.numeric(8, 2)"),
        ("tip", "pg_catalog.numeric"),
    ),
)
def test_postgres_types_a_column_that_is_None_in_the_first_two_operands(
    tmp_path: Path, value: str, kind: str
) -> None:
    text = (
        "shape Visit:\n    came: Timestamp\n    left: Timestamp\n    scan: Bytes\n"
        "    fare: Decimal(8, 2)\n    tip: Decimal\n\n"
        'source visits: Visit = postgres.table("visits")\n\n'
        "query none:\n    from visits\n    select v = None\n\n"
        f"query some:\n    from visits\n    select v = {value}\n\n"
        "query q:\n    union all none, none, some\n"
    )
    result = emit_sql(tmp_path, text, "postgres")
    assert (result.code, result.err) == (0, b""), result
    assert result.text.count(f"CAST(NULL AS {kind}) AS") == 2


@pytest.mark.parametrize("texts", ({}, {1: "a", 2: "B", 9: "c"}))
@pytest.mark.parametrize("dialect", ["postgres", "mysql", "sqlite"])
def test_literal_walk_expands_like_typed_values(
    tmp_path: Path, dialect: str, texts: dict[int | None, str]
) -> None:
    def vertex(key: int | None) -> str:
        return f'"{texts[key]}"' if key in texts else str(key)

    kind = "Text" if texts else "Int"
    for mode, depth, rows in (
        ("distinct", "", [(1,), (2,), (None,)]),
        (
            "all limit 2",
            ", depth",
            [(1, 0), (2, 1), (2, 1), (1, 2), (None, 2), (1, 2), (None, 2)],
        ),
    ):
        start = "query result:\n    let walk:\n"
        end = f"    from walk\n    select vertex{depth}\n"
        graph = emit_sql(
            tmp_path,
            start
            + f"        recursive union {mode}:\n            anchor {vertex(1)}\n"
            + "".join(
                f"            step {vertex(a)}, {vertex(b)}\n"
                for a, b in ((1, 2), (1, 2), (2, 1), (2, None), (None, 9))
            )
            + end,
            dialect,
        )
        fields = f"vertex: {kind} | None" + (", depth: Int" if depth else "")
        explicit = emit_sql(
            tmp_path,
            start
            + f"        values({fields}):\n"
            + "".join(
                f"            {', '.join([vertex(key), *map(str, more)])}\n"
                for key, *more in rows
            )
            + end,
            dialect,
        )
        assert (graph.code, explicit.code) == (0, 0)
        assert graph.text == explicit.text
        if dialect == "sqlite":
            db = sqlite3.connect(":memory:")
            try:
                assert Counter(db.execute(graph.text)) == Counter(
                    (texts.get(key, key), *more) for key, *more in rows
                )
            finally:
                db.close()


_REACHABLE = """query q:
    let walk:
        recursive union distinct:
            anchor sales.qty
            step sales.qty, sales.id
    from walk
    select vertex
"""


@pytest.mark.parametrize("target", ("postgres", "mysql", "sqlite"))
def test_recursive_union_reads_the_same_source_twice_without_capturing_it(
    tmp_path: Path, target: str
) -> None:
    text = _source(_REACHABLE, target).replace('"sales"', '"$LET$2$2$walk"')
    result = emit_sql(tmp_path, text, target, "--format", "json")
    assert (result.code, result.err) == (0, b""), result
    (query,) = result.json["artifacts"]
    assert query["name"] == "q"
    sql = query["sql"]
    assert sql.count("$LET$2$2$walk") >= 2
    assert "WITH RECURSIVE " in sql
    assert "\nUNION\n" in sql
    assert "UNION ALL" not in sql and "cte_max_recursion_depth" not in sql
    if target == "sqlite":
        with closing(sqlite3.connect(":memory:")) as db:
            db.executescript(
                'CREATE TABLE "$LET$2$2$walk"(id INTEGER PRIMARY KEY, '
                "region TEXT NOT NULL DEFAULT 'r', nation TEXT, qty INTEGER, rate REAL);"
                'INSERT INTO "$LET$2$2$walk"(id, qty) VALUES (1, 2), (2, 1), (3, 2), (4, NULL);'
            )
            cursor = db.execute(sql)
            assert [field[0] for field in cursor.description] == ["vertex"]
            assert Counter(cursor) == Counter([(None,), (1,), (2,), (3,)])


def test_sqlite_recursive_union_deduplicates_vertices_without_a_depth_cutoff(
    tmp_path: Path,
) -> None:
    body = """shape Edge:
    src: Int | None
    dst: Int | None

source edges: Edge = sqlite.table("edges")

""" + _REACHABLE.replace("sales.qty, sales.id", "edges.src, edges.dst")
    sql = _emitted(tmp_path, body, "sqlite", "q")
    with closing(sqlite3.connect(":memory:")) as db:
        db.executescript(
            "CREATE TABLE sales(id INTEGER PRIMARY KEY, region TEXT NOT NULL DEFAULT 'r', "
            "nation TEXT, qty INTEGER, rate REAL);"
            "CREATE TABLE edges(src INTEGER, dst INTEGER);"
            "INSERT INTO edges VALUES (0, 0), (0, 1), (2, 1), (2, NULL), (NULL, -1);"
        )
        assert db.execute(sql).fetchall() == []
        db.execute("INSERT INTO sales(qty) VALUES (0), (0)")
        db.executemany(
            "INSERT INTO edges VALUES (?, ?)", ((i, i + 1) for i in range(1200))
        )
        expected = Counter((i,) for i in [None, *range(1201)])
        assert Counter(db.execute(sql)) == expected


@pytest.mark.parametrize("dialect", ("postgres", "mysql", "sqlite"))
def test_table_distances_choose_the_nearest_seed_beyond_the_bounded_walk(
    tmp_path: Path, dialect: str
) -> None:
    body = f"""shape Edge:
    src: Int | None
    dst: Int | None
source edges: Edge = {dialect}.table("edges")
query q:
    let walk:
        recursive union distinct as distances:
            anchor sales.qty
            step edges.src, edges.dst
    from walk
    select vertex, distance
"""
    sql = _emitted(tmp_path, body, dialect, "q")
    assert "WITH RECURSIVE " in sql and "cte_max_recursion_depth" not in sql
    if dialect != "sqlite":
        return

    edges: list[tuple[int | None, int | None]] = [
        *((i, i + 1) for i in range(42)),
        (0, 0),
        (0, 1),
        (1, 0),
        (2, 6),
        (42, 30),
        (42, None),
        (None, -1),
        (-1, -2),
    ]
    with closing(sqlite3.connect(":memory:")) as db:
        db.executescript(
            "CREATE TABLE sales(qty INTEGER); CREATE TABLE edges(src, dst);"
        )
        # Stop a regression that revisits a cycle without a terminating bound.
        db.set_progress_handler(lambda: 1, 5_000_000)
        db.executemany("INSERT INTO edges VALUES (?, ?)", edges)
        starts: list[list[int | None]] = [[], [0], [0, 0, 20], [None, 20]]
        for seeds in starts:
            db.execute("DELETE FROM sales")
            db.executemany("INSERT INTO sales VALUES (?)", [(s,) for s in seeds])
            # Visit each vertex once in breadth-first order, independent of SQL.
            distance = dict.fromkeys(seeds, 0)
            frontier = set(seeds)
            while frontier:
                following = set()
                for src, dst in edges:
                    if src is not None and src in frontier and dst not in distance:
                        distance[dst] = distance[src] + 1
                        following.add(dst)
                frontier = following
            assert Counter(db.execute(sql)) == Counter(distance.items())

        # Parallel edges must not turn this three-edge cycle and exit into
        # more than a thousand rounds of recursion.
        db.executescript(
            "DELETE FROM sales; INSERT INTO sales VALUES (0); DELETE FROM edges;"
        )
        db.executemany(
            "INSERT INTO edges VALUES (?, ?)", [(0, 1)] * 1025 + [(1, 0), (1, 2)]
        )
        assert sorted(db.execute(sql)) == [(0, 0), (1, 1), (2, 2)]

        only_distance = _emitted(
            tmp_path, body.replace("vertex, distance", "distance"), dialect, "q"
        )
        db.set_authorizer(
            lambda action, table, column, *_: (
                sqlite3.SQLITE_DENY
                if action == sqlite3.SQLITE_READ and column == "dst"
                else sqlite3.SQLITE_OK
            )
        )
        with pytest.raises(sqlite3.DatabaseError, match="prohibited"):
            db.execute(only_distance)


@pytest.mark.parametrize("mode", ("distinct", "all limit 12"))
def test_table_distances_do_not_grow_with_the_number_of_walks(
    tmp_path: Path, mode: str
) -> None:
    body = _REACHABLE.replace("distinct", f"{mode} as distances")
    body = body.replace("sales.qty, sales.id", "edges.src, edges.dst")
    sql = _emitted(
        tmp_path,
        "shape Edge:\n    src: Int\n    dst: Int\n"
        'source edges: Edge = sqlite.table("edges")\n'
        + body.replace("select vertex", "select vertex, distance"),
        "sqlite",
        "q",
    )
    with closing(sqlite3.connect(":memory:")) as db:
        db.executescript(
            "CREATE TABLE sales(qty INTEGER); INSERT INTO sales VALUES (0);"
            "CREATE TABLE edges(src INTEGER NOT NULL, dst INTEGER NOT NULL);"
        )
        # Every one of 40 people knows each of them. There are 1,600 edges, and 40 to
        # the power of 12 walks with 12 of them. No shortest walk has more than one.
        db.executemany("INSERT INTO edges VALUES (?, ?)", product(range(40), repeat=2))
        db.set_progress_handler(lambda: 1, 5_000_000)
        found = Counter(db.execute(sql))
    assert found == Counter((vertex, int(vertex > 0)) for vertex in range(40))


@pytest.mark.parametrize("mode", ("distinct", "all limit 2"))
def test_shortest_distances_on_every_three_vertex_text_graph(
    tmp_path: Path, mode: str
) -> None:
    sql = _emitted(
        tmp_path,
        f"""shape Edge:
    src: Text | None
    dst: Text | None
source edges: Edge = sqlite.table("edges")
query q:
    let walk:
        recursive union {mode} as distances:
            anchor sales.nation
            step edges.src, edges.dst
    from walk
    select vertex, distance
""",
        "sqlite",
        "q",
    )
    vertices = ("a", "A", None)
    pairs = list(product(vertices, repeat=2))
    with closing(sqlite3.connect(":memory:")) as db:
        db.executescript(
            "CREATE TABLE sales(id INTEGER PRIMARY KEY, region TEXT NOT NULL DEFAULT 'r', "
            "nation TEXT COLLATE NOCASE, qty INTEGER, rate REAL);"
            "CREATE TABLE edges(src TEXT COLLATE NOCASE, dst TEXT COLLATE NOCASE);"
        )
        db.set_progress_handler(lambda: 1, 5_000_000)
        for mask in product((False, True), repeat=len(pairs)):
            edges = list(compress(pairs, mask))
            db.execute("DELETE FROM edges")
            db.executemany("INSERT INTO edges VALUES (?, ?)", edges * 2)
            for start in product((False, True), repeat=len(vertices)):
                seeds = list(compress(vertices, start))
                db.execute("DELETE FROM sales")
                db.executemany(
                    "INSERT INTO sales(nation) VALUES (?)", [(s,) for s in seeds] * 2
                )
                # Three vertices leave at most two edges on any simple path.
                distance = dict.fromkeys(seeds, 0)
                for depth in (1, 2):
                    reached = set(distance)
                    for src, dst in edges:
                        if src is not None and src in reached:
                            distance.setdefault(dst, depth)
                assert Counter(db.execute(sql)) == Counter(distance.items()), (
                    seeds,
                    edges,
                )


_TEXT_WALK = """shape Edge:
    src: {kind} | None
    dst: {kind} | None
    {index}
source edges: Edge = {dialect}.table("edges")
query q:
    let walk:
        recursive union {mode}:
            anchor edges.dst
            step edges.src, edges.dst
    from walk
    select vertex
"""


def test_a_postgres_walk_compares_a_text_so_that_an_index_of_its_key_serves(
    tmp_path: Path,
) -> None:
    """The collation `default` gives way to that of the edge key, and after the walk to that of any
    other column. The second test tells apart what a nondeterministic collation takes for equal."""
    walk = _TEXT_WALK.replace("    {index}\n", "")
    body = walk.format(kind="Text", dialect="postgres", mode="distinct")
    sql = _emitted(tmp_path, body, "postgres", "q")
    assert '    "edges"."src" AS "$edge_key"\n' in sql
    (vertex, test) = re.findall(
        r'^INNER JOIN "[^"]*" ON ("[^"]*\$walk"\."vertex") = "e"\."\$edge_key"(.*)$',
        sql,
        re.M,
    )[0]
    assert test == f' AND {vertex} COLLATE "C" = "e"."$edge_key"'
    text = 'AS pg_catalog.text) COLLATE "default" AS "vertex"'
    assert (sql.count(text), sql.count('COLLATE "C"')) == (4, 1)

    body = walk.format(kind="Text", dialect="postgres", mode="all limit 1")
    sql = _emitted(tmp_path, body, "postgres", "q")
    assert (
        'ON ("$walk$1"."vertex" = "edges"."src")'
        ' AND ("$walk$1"."vertex" COLLATE "C" = "edges"."src")\n'
    ) in sql
    assert sql.count('COLLATE "C"') == 1
    # An integer needs one test and no collation.
    body = walk.format(kind="Int", dialect="postgres", mode="distinct")
    sql = _emitted(
        tmp_path,
        body.replace("edges.dst\n            step", "sales.qty\n            step"),
        "postgres",
        "q",
    )
    assert re.search(
        r'^INNER JOIN .* ON "[^"]*"\."vertex" = "e"\."\$edge_key"$', sql, re.M
    )
    assert "COLLATE" not in sql


@pytest.mark.parametrize("kind", ("Int", "Text"))
@pytest.mark.parametrize(
    ("index", "served"),
    (
        ("", False),
        ("by_src = index(src)", True),
        ("edge_key = unique(src, dst)", True),
        ("by_dst = index(dst, src)", False),
        ("known = index(src) when src is not None", False),
    ),
)
def test_a_mysql_walk_stores_its_edges_unless_their_table_has_an_index(
    tmp_path: Path, kind: str, index: str, served: bool
) -> None:
    body = _TEXT_WALK.format(kind=kind, dialect="mysql", mode="distinct", index=index)
    sql = _emitted(tmp_path, body, "mysql", "q")
    # The last operand is the step. The LIMIT behind the walk stands in both forms.
    step, rest = sql[sql.rindex("\nUNION\n") :].split("\nINNER JOIN ", 1)
    every_row = "\nLIMIT 18446744073709551615\n)"
    assert (every_row in step) is not served
    assert (" = UNHEX(HEX(" in rest) is (served and kind == "Text")
    assert re.search(r"\nFROM `[^`]*\$walk`" + re.escape(every_row), rest)


@pytest.mark.parametrize("mode", ("distinct", "distinct as distances"))
def test_a_mysql_walk_tells_its_row_to_a_reader_of_a_value_that_can_fail(
    tmp_path: Path, mode: str
) -> None:
    """Behind a JOIN the filter asks the walk whether the row is there, by a column that each row
    of the walk has."""
    walk = _REACHABLE.replace("query q:", "table reached:").replace("distinct", mode)
    for test, asks in (
        ("reached.vertex / sales.id > 1", True),
        ("reached.vertex == 2", False),
    ):
        body = (
            f"{walk}\nquery q:\n    from sales\n"
            "    left join reached on reached.vertex == sales.id\n"
            f"    where {test}\n    select sales.id\n"
        )
        result = emit_sql(tmp_path, _source(body, "mysql"), "mysql")
        assert result.code == 0, result
        sql = result.text.rsplit("-- q\n", 1)[1]
        *_, columns = re.findall(r"\nSELECT ([^\n]*)\nFROM `[^`]*\$walk`", sql)
        assert columns.endswith(", 1 AS `__pietto_kept`") == asks
        assert ("`reached`.`__pietto_kept`" in sql) == asks


def test_a_mysql_file_stores_each_step_that_another_one_reads(tmp_path: Path) -> None:
    """MySQL would merge the steps into one join and begin it at edges that no seed reaches. It
    merges the last step, and a JOIN that somebody wrote."""
    body = _TEXT_WALK.format(kind="Int", dialect="mysql", mode="all limit 3", index="")
    written = """
query other:
    let near:
        from edges
        inner join sales on sales.qty == edges.src
        select edges.dst
    from near
    select dst
"""
    every_row = "LIMIT 18446744073709551615"
    for name, ends in (("q", [every_row, every_row, "),"]), ("other", [")"])):
        sql = _emitted(tmp_path, body + written, "mysql", name)
        joins = re.findall(r"\nINNER JOIN `(?:edges|sales)` [^\n]*\n([^\n]*)", sql)
        assert joins == ends


def test_recursive_let_keeps_private_columns_and_source_checks() -> None:
    for mode, column in (
        ("distinct", "edge_key"),
        ("distinct", "depth"),
        ("distinct as distances", "edge_key"),
        ("distinct as distances", "depth"),
        ("distinct as distances", "path_0"),
        ("all limit 0 as paths", "path_1"),
        ("all limit 2 as distances", "depth"),
        ("all limit 2 as distances", "path_0"),
    ):
        walk = _REACHABLE.replace("distinct", mode)
        assert _found(walk.replace("select vertex", f"select {column}")) == [
            ("PIE-S2102", 7, 12)
        ]
    assert _found(_REACHABLE.replace("sales.qty", "sales.region")) == [
        ("PIE-P1000", 5, 32)
    ]
    assert _found(_REACHABLE.replace("sales.qty", "sales.rate")) == [
        ("PIE-P1000", 4, 20)
    ]
    assert _found(_REACHABLE.replace("select vertex", "select distinct vertex")) == [
        ("PIE-S2334", 7, 12)
    ]


@pytest.mark.parametrize("dialect", ("postgres", "mysql", "sqlite"))
def test_bounded_table_walk_keeps_visits_and_checks_even_the_zero_step(
    tmp_path: Path, dialect: str
) -> None:
    def walk(limit: int, columns: str, output: str = "") -> str:
        body = _REACHABLE.replace("distinct", f"all limit {limit}{output}")
        return _emitted(tmp_path, body.replace("select vertex", columns), dialect, "q")

    statements = [walk(limit, "select vertex, depth") for limit in range(13)]
    assert all("UNION ALL" in sql and "INNER JOIN" in sql for sql in statements)
    if dialect != "sqlite":
        return

    # Two seeds at 1, a cycle 1 -> 2 -> 1, a branch to 3 and a NULL seed.
    with closing(sqlite3.connect(":memory:")) as db:
        db.executescript(
            "CREATE TABLE sales(id INTEGER PRIMARY KEY, region TEXT NOT NULL DEFAULT 'r', "
            "nation TEXT, qty INTEGER, rate REAL);"
            "INSERT INTO sales(id, qty) VALUES (1, 2), (2, 1), (3, 1), (4, NULL);"
        )
        rows = [(1, 0), (1, 0), (2, 0), (None, 0)]
        for depth, sql in enumerate(statements):
            if depth:
                visits = [1, 2, 2, 3, 3] if depth % 2 else [1, 1, 2, 3]
                rows.extend((vertex, depth) for vertex in visits)
            assert Counter(db.execute(sql)) == Counter(rows)

        paths = walk(12, "select vertex, depth, path_12", " as paths")
        assert Counter(db.execute(paths)) == Counter(
            (v, d, v if d == 12 else None) for v, d in rows
        )
        distances = walk(12, "select vertex, distance", " as distances")
        assert Counter(db.execute(distances)) == Counter(
            [(1, 0), (2, 0), (None, 0), (3, 1)]
        )

        # Access to the destination is required even if only depth is read.
        db.set_authorizer(
            lambda action, table, column, *_: (
                sqlite3.SQLITE_DENY
                if action == sqlite3.SQLITE_READ and column == "id"
                else sqlite3.SQLITE_OK
            )
        )
        for limit in (0, 1):
            sql = walk(limit, "select depth")
            with pytest.raises(sqlite3.DatabaseError, match="prohibited"):
                db.execute(sql)


def test_composite_walk_compares_every_component_and_keeps_path_copies(
    tmp_path: Path,
) -> None:
    body = """shape Edge:
    src: Text | None
    src_id: Int
    dst: Text | None
    dst_id: Int
source edges: Edge = sqlite.table("edges")
query q:
    let walk:
        recursive union {mode}:
            anchor (sales.nation, sales.qty)
            step (edges.src, edges.src_id), (edges.dst, edges.dst_id)
    from walk
    select vertex_1, vertex_2{suffix}
"""
    with closing(sqlite3.connect(":memory:")) as db:
        db.executescript(
            "CREATE TABLE sales(id INTEGER PRIMARY KEY, region TEXT NOT NULL DEFAULT 'r', "
            "nation TEXT COLLATE NOCASE, qty INTEGER, rate REAL);"
            "CREATE TABLE edges(src TEXT COLLATE NOCASE, src_id INTEGER NOT NULL, "
            "dst TEXT COLLATE NOCASE, dst_id INTEGER NOT NULL);"
            "INSERT INTO sales(nation, qty) VALUES ('a', 1), ('A', 1);"
            "INSERT INTO edges VALUES ('a', 1, 'x|y', 2), ('a', 1, 'x|y', 2),"
            "('x|y', 2, 'a', 1), ('A', 1, NULL, 1), (NULL, 1, 'lost', 3),"
            "('a', 2, 'wrong', 4);"
        )
        paths = [
            ("a", 1, 0, "a", 1, None, None, None, None),
            ("A", 1, 0, "A", 1, None, None, None, None),
            (None, 1, 1, "A", 1, None, 1, None, None),
            *[("x|y", 2, 1, "a", 1, "x|y", 2, None, None)] * 2,
            *[("a", 1, 2, "a", 1, "x|y", 2, "a", 1)] * 2,
        ]
        distances = [("a", 1, 0), ("A", 1, 0), ("x|y", 2, 1), (None, 1, 1)]
        for mode, suffix, expected in (
            ("distinct", "", [row[:2] for row in distances]),
            ("distinct as distances", ", distance", distances),
            ("all limit 2 as distances", ", distance", distances),
            (
                "all limit 2 as paths",
                ", depth, path_0_1, path_0_2, path_1_1, path_1_2, path_2_1, path_2_2",
                paths,
            ),
        ):
            query = body.format(mode=mode, suffix=suffix)
            sql = _emitted(tmp_path, query, "sqlite", "q")
            assert Counter(db.execute(sql)) == Counter(expected), mode


def test_literal_distances_start_from_every_seed_and_stop_at_the_bound(
    tmp_path: Path,
) -> None:
    text = """query q:
    let walk:
        recursive union {mode} as distances:
            anchor "a"
            anchor "a"
            anchor "A"
            step "a", "a "
            step "a ", "B"
            step "A", "B"
            step "B", "a"
            step "B", None
            step None, "lost"
    from walk
    select vertex, distance
"""
    roots = [("a", 0), ("A", 0)]
    first = [*roots, ("a ", 1), ("B", 1)]
    with closing(sqlite3.connect(":memory:")) as db:
        for mode, rows in (
            ("all limit 0", roots),
            ("all limit 1", first),
            ("distinct", [*first, (None, 2)]),
        ):
            sql = _emitted(tmp_path, text.format(mode=mode), "sqlite", "q")
            assert Counter(db.execute(sql)) == Counter(rows), mode


def test_literal_paths_keep_all_four_components_through_step_twelve(
    tmp_path: Path,
) -> None:
    text = """query q:
    let walk:
        recursive union all limit 12 as paths:
            anchor ("a|b", 2, "c", -1)
            step ("a|b", 2, "c", -1), ("a", 2, "b|c", -2)
            step ("a", 2, "b|c", -2), ("a|b", 2, "c", -1)
    from walk
    select depth, vertex_1, vertex_2, vertex_3, vertex_4, path_0_1, path_11_3, path_12_4
"""
    sql = _emitted(tmp_path, text, "sqlite", "q")
    with closing(sqlite3.connect(":memory:")) as db:
        assert Counter(db.execute(sql)) == Counter(
            (
                depth,
                *(("a", 2, "b|c", -2) if depth % 2 else ("a|b", 2, "c", -1)),
                "a|b",
                "b|c" if depth >= 11 else None,
                -1 if depth == 12 else None,
            )
            for depth in range(13)
        )


def test_a_name_given_to_two_sets_is_one_error() -> None:
    body = "table r:\n    union all sales, sales\n\n"
    assert _found(body + body) == [("PIE-S2001", 4, 1)]


def test_a_set_that_reads_itself_is_a_cycle() -> None:
    body = "query a:\n    from q\n    select id\n\nquery q:\n    union all sales, a\n"
    assert [code for code, *_ in _found(body)] == ["PIE-S2302"]


def test_a_total_over_a_set_is_judged_as_one_over_its_operand() -> None:
    """A row that a JOIN repeats is repeated in a set of such rows too."""

    body = (
        "query pairs:\n    from sales\n    let s = sales\n"
        "    inner join s on sales.region == s.region\n"
        "    select id = sales.id, qty = sales.qty\n\n"
        "query both:\n    union all pairs, pairs\n\n"
        "query q:\n    from {read}\n    select total = sum(qty)\n"
    )
    codes = [
        [code for code, line, _ in _found(body.format(read=read)) if line >= 11]
        for read in ("pairs", "both")
    ]
    assert codes[0] == codes[1] == ["PIE-S2381"]
    (found,) = [
        item
        for item in check(_source(body.format(read="both"))).diagnostics
        if item.code == "PIE-S2381"
    ]
    assert "JOIN s of query pairs, read through query both:" in found.message


def test_a_set_reads_every_group_of_a_table_that_another_reader_narrows(
    tmp_path: Path,
) -> None:
    """The rewrite of a grouped table keeps the groups that its one reader needs. An
    operand of a set is a reader too."""

    text = """\
shape Part:
    id: Int
    brand: Text
    part_key = unique(id)

shape Line:
    part: Int
    qty: Int

source parts: Part = postgres.table("parts")

source lines: Line = postgres.table("lines")

table totals:
    from lines
    group by part
    select part, total = count()

table others:
    from lines
    select part, total = qty

table every:
    except distinct others, {operand}

query q:
    from parts
    inner join totals on totals.part == parts.id
    inner join every on every.part == totals.part
    where parts.brand == "x"
    select parts.id, t = totals.total, o = every.total
"""
    changed = {}
    for operand in ("totals", "others"):
        written = {
            emit_sql(
                tmp_path, text.format(operand=operand), "postgres", *options
            ).text.split("-- q\n")[1]
            for options in ((), ("--rewrite-rules", "off"))
        }
        changed[operand] = len(written) == 2
    assert changed == {"totals": False, "others": True}
    # A statement that does not read the set is rewritten beside it, also where it leaves out the
    # operands.
    text = text.format(operand="others")
    text = text.replace("    inner join every on every.part == totals.part\n", "")
    text = text.replace(", o = every.total", "")
    alone, off = (
        emit_sql(tmp_path, text, "postgres", *options).text.split("-- q\n")[1]
        for options in ((), ("--rewrite-rules", "off"))
    )
    assert alone != off


def test_a_set_in_a_relation_let_reads_the_lets_beside_it(tmp_path: Path) -> None:
    body = (
        "query q:\n"
        "    let small:\n        from sales\n        where id < 3\n        select id\n"
        "    let large:\n        from sales\n        where id > 5\n        select id\n"
        "    let both:\n        union all small, large\n"
        "    from both\n    select id\n"
    )
    sql = _emitted(tmp_path, body, "postgres", "q")
    assert sql.count("UNION ALL") == 1


_ROWS = [
    (1, "a", None, 1, 0.0),
    (2, "a", None, 1, -0.0),
    (3, "b", "x", None, 1.5),
    (4, "a", None, 1, 0.0),
    (5, "b", "x", None, 1.5),
    (6, "c", "", 2, None),
]


@pytest.mark.parametrize("kind", ("union", "intersect", "except"))
@pytest.mark.parametrize("quantifier", ("all", "distinct"))
@pytest.mark.parametrize("operands", ("a, b", "a, b, c", "b, a, a"))
def test_sqlite_gives_each_row_as_often_as_the_law_says(
    tmp_path: Path, kind: str, quantifier: str, operands: str
) -> None:
    """INTERSECT ALL and EXCEPT ALL, which SQLite does not have, among them."""

    tests = {"a": "id < 6", "b": "id > 2", "c": "id == 1"}
    body = "".join(
        f"query {name}:\n    from sales\n    where {test}\n"
        "    select region, nation, qty, rate\n\n"
        for name, test in tests.items()
    )
    body += f"query q:\n    {kind} {quantifier} {operands}\n"
    sql = _emitted(tmp_path, body, "sqlite", "q")
    holds = {
        "a": lambda row: row[0] < 6,
        "b": lambda row: row[0] > 2,
        "c": lambda row: row[0] == 1,
    }
    sides = [
        Counter(row[1:] for row in _ROWS if holds[name](row))
        for name in operands.split(", ")
    ]
    expected = sides[0]
    for side in sides[1:]:
        if kind == "union":
            expected = expected + side
        elif kind == "intersect":
            expected = expected & side
        elif quantifier == "all":
            expected = expected - side
        else:
            expected = Counter({row: 1 for row in expected if row not in side})
    if quantifier == "distinct":
        expected = Counter(dict.fromkeys(expected, 1))
    with sqlite3.connect(":memory:") as database:
        database.execute(
            "CREATE TABLE sales (id INTEGER, region TEXT, nation TEXT, qty INTEGER,"
            " rate REAL)"
        )
        database.executemany("INSERT INTO sales VALUES (?, ?, ?, ?, ?)", _ROWS)
        assert Counter(database.execute(sql).fetchall()) == expected


@pytest.mark.parametrize("target", ("postgres", "mysql", "sqlite"))
def test_a_set_compares_durations(tmp_path: Path, target: str) -> None:
    body = (
        "query a:\n    from sales\n    where id < 6\n    select stay = minutes(qty)\n\n"
        "query b:\n    from sales\n    where id > 2\n    select stay = seconds(60 * qty)\n\n"
        "query q:\n    {} a, b\n"
    )
    a, b = (
        Counter(None if row[3] is None else row[3] * 60_000_000 for row in rows)
        for rows in (
            [row for row in _ROWS if row[0] < 6],
            [row for row in _ROWS if row[0] > 2],
        )
    )
    expected = {
        "union distinct": Counter(dict.fromkeys(a + b, 1)),
        "intersect all": a & b,
        "intersect distinct": Counter(dict.fromkeys(a & b, 1)),
        "except all": a - b,
        "except distinct": Counter(dict.fromkeys(set(a) - set(b), 1)),
    }
    for form, rows in expected.items():
        sql = _emitted(tmp_path, body.format(form), target, "q")
        if target != "sqlite":
            continue
        with sqlite3.connect(":memory:") as database:
            database.execute("CREATE TABLE sales (id, region, nation, qty, rate)")
            database.executemany("INSERT INTO sales VALUES (?, ?, ?, ?, ?)", _ROWS)
            assert Counter(row for (row,) in database.execute(sql)) == rows, form


_RIGHT = """\
query a:
    from sales
    where id < 5
    select region, n = qty

query b:
    from sales
    select region, n = None

query c:
    from sales
    select region, n = id

"""


def _mysql(tmp_path: Path, body: str, name: str = "q") -> str:
    return " ".join(_emitted(tmp_path, body, "mysql", name).split())


@pytest.mark.parametrize("kind", ("union", "intersect", "except"))
@pytest.mark.parametrize("quantifier", ("all", "distinct"))
def test_mysql_keeps_a_year_beside_a_tinyint(
    tmp_path: Path, kind: str, quantifier: str
) -> None:
    """Either Int can be YEAR 2155, which a TINYINT would turn into 127."""
    for operands in ("a, c", "c, a"):
        sql = _mysql(
            tmp_path, f"{_RIGHT}query q:\n    {kind} {quantifier} {operands}\n"
        )
        assert sql.count("`n` + 0 AS `n`") == 2
        assert "AS SIGNED" not in sql
        assert " + 0 AS `s`" not in sql


_SUBS = """\
enum State:
    open
    closed

shape Sub:
    id: Int
    ends: Date | None
    at: Timestamp | None
    made: Instant | None
    seats: Int | None
    state: State | None

source subs: Sub = mysql.table("subs")

source old_subs: Sub = mysql.table("old_subs")

table every:
    union all subs, old_subs

table days:
    from every
    group by ends
    select ends, n = count()

"""


@pytest.mark.parametrize(
    ("read", "test"),
    [
        ("from every\n    where ends is None", "WHERE (`ends` <=> NULL)"),
        ("from every\n    where at is None and id > 1", "(`at` <=> NULL)"),
        ("from every\n    where not (at is not None)", "NOT (NOT (`at` <=> NULL))"),
        ("from days\n    where ends is None", "WHERE (`ends` <=> NULL)"),
        (
            "from subs\n    where any(e.ends is None and e.id == subs.id for e in every)",
            "`ends` <=> NULL",
        ),
        ("from every\n    where made is None", "WHERE (`made` <=> NULL)"),
        # A test that not each row has to pass, or that MySQL answers with no date.
        ("from every\n    where ends is None or id == 1", "`ends` IS NULL"),
        ("from every\n    where ends is not None", "`ends` IS NOT NULL"),
        ("from every\n    where seats is None", "`seats` IS NULL"),
        # A table, whose rows MySQL reads without a text of the condition.
        ("from subs\n    where ends is None", "WHERE `ends` IS NULL"),
    ],
)
def test_mysql_tests_a_day_of_a_set_for_none_without_a_zero_date(
    tmp_path: Path, read: str, test: str
) -> None:
    """Where the column is NOT NULL in every table, MySQL pushes `ends = '0000-00-00'` into the
    set for `ends IS NULL`, which the default `sql_mode` refuses."""
    result = emit_sql(
        tmp_path, f"{_SUBS}query q:\n    {read}\n    select k = 1\n", "mysql"
    )
    assert result.code == 0, result
    sql = result.text.rsplit("-- q\n", 1)[1]
    assert test in sql
    assert ("<=> NULL" in sql) == ("<=>" in test)


def test_mysql_gives_the_labels_of_a_set_one_collation(tmp_path: Path) -> None:
    """MySQL refuses a UNION of two columns with different collations."""
    result = emit_sql(tmp_path, _SUBS, "mysql")
    assert result.code == 0, result
    sql = result.text.split("-- every\n")[1].split("-- days\n")[0]
    assert sql.count("`state` COLLATE utf8mb4_0900_bin AS `state`") == 2
    assert sql.count("`seats` + 0 AS `seats`") == 2


def test_mysql_groups_the_rows_of_a_set_that_compares_them(tmp_path: Path) -> None:
    """Its own INTERSECT and EXCEPT lose copies, read a NULL as 0 and cannot be read
    twice. Each operand has the one collation that MySQL needs to compare Texts."""

    having = {
        "intersect": "MIN(`s`) = 1 AND MAX(`s` = 2) = 1 AND MAX(`s`) = 3",
        "except": "MAX(`s`) = 1",
    }
    for kind, test in having.items():
        sql = _mysql(tmp_path, f"{_RIGHT}query q:\n    {kind} distinct a, b, c\n")
        tags = (1, 2, 3) if kind == "intersect" else (1, 2, 2)
        columns = ("`n` + 0 AS `n`", "NULL AS `n`", "`n` + 0 AS `n`")
        rows = " UNION ALL ".join(
            "SELECT `region` COLLATE utf8mb4_0900_bin AS `region`, "
            f"{column}, {tag} AS `s` FROM `{name}`"
            for column, tag, name in zip(columns, tags, "abc", strict=True)
        )
        assert sql.endswith(
            f"`region` AS `region`, `n` AS `n` FROM ( {rows} ) AS `u` "
            "GROUP BY `region`, `n` "
            f"HAVING {test}"
        ), sql
        assert " INTERSECT " not in sql and " EXCEPT " not in sql
        assert "hash_set_operations" not in sql


@pytest.mark.parametrize("joined", [True, False])
def test_mysql_names_the_rows_of_a_set_beside_an_output_with_a_collate(
    tmp_path: Path, joined: bool
) -> None:
    """Its server warns that a bare key may be that output (1052)."""
    join = "    let r = c\n    inner join r on r.region == t.region\n" if joined else ""
    sql = _mysql(
        tmp_path,
        f"{_RIGHT}table t:\n    union distinct a, b\n\nquery q:\n    from t\n{join}"
        "    select x = t.region, y = t.n\n",
    )
    collate, table = (" COLLATE utf8mb4_0900_bin", "`u`.") if joined else ("", "")
    assert f"SELECT `region`{collate} AS `region`, `n` AS `n` FROM ( SELECT" in sql
    assert f") AS `u` GROUP BY {table}`region`, `n`" in sql


def test_mysql_numbers_the_copies_of_a_row_for_an_all_form(tmp_path: Path) -> None:
    sql = _mysql(tmp_path, f"{_RIGHT}query q:\n    except all a, b, c\n")
    # `a - b - c` takes the copies in b and in c away: one number runs over both.
    assert sql.count("ROW_NUMBER() OVER (PARTITION BY") == 2
    assert "`__pietto_rest` AS ( SELECT" in sql
    assert sql.endswith(", `n`, `n2` HAVING MAX(`s`) = 1"), sql


@pytest.mark.parametrize("value", ("qty + 1", "sum(qty)"))
def test_a_mysql_except_all_of_three_operands_compiles_beside_any_number(
    tmp_path: Path, value: str
) -> None:
    """The rest of the operands is a relation with columns of its own: two relations of one
    name sent the compiler round for ever."""

    path = tmp_path / "rest.pietto"
    path.write_text(
        _source(
            f"{_RIGHT}query more:\n    from sales\n    select n = {value}\n\n"
            "query q:\n    except all a, c, c\n",
            "mysql",
        )
    )
    run = "import sys; from pietto import cli; sys.exit(cli.main(sys.argv[1:]))"
    command = [sys.executable, "-c", run, "emit-sql", str(path), "--dialect", "mysql"]
    result = subprocess.run(command, capture_output=True, timeout=60)
    assert (result.returncode, result.stderr) == (0, b""), result


@pytest.mark.parametrize("name", ("__pietto_rest", "other"))
def test_a_mysql_except_all_reads_a_table_with_the_name_of_its_own_relation(
    tmp_path: Path, name: str
) -> None:
    """The relation that holds the rest of the operands took the name of a source or of a table,
    and an operand then read the wrong rows, or the compiler never ended."""

    table = "__pietto_rest" if name == "other" else "theirs"
    path = tmp_path / "rest.pietto"
    path.write_text(
        _source(
            f'source {name}: Sale = mysql.table("{table}")\n\n'
            "query more:\n    from sales\n    select n = qty + 1\n\n"
            f"query q:\n    except all {name}, sales, {name}\n",
            "mysql",
        )
    )
    run = "import sys; from pietto import cli; sys.exit(cli.main(sys.argv[1:]))"
    command = [sys.executable, "-c", run, "emit-sql", str(path), "--dialect", "mysql"]
    result = subprocess.run(command, capture_output=True, timeout=60)
    assert (result.returncode, result.stderr) == (0, b""), result
    sql = result.stdout.decode()
    assert "`__pietto_rest2` AS (" in sql
    assert sql.count(f"FROM `{table}`") == 2
    assert "`__pietto_rest` AS (" not in sql


def test_mysql_takes_128_operands_of_an_intersect(tmp_path: Path) -> None:
    for kind, count, code in (
        ("intersect", 128, 0),
        ("intersect", 129, 1),
        ("except", 300, 0),
    ):
        for quantifier in ("all", "distinct"):
            text = f"query q:\n    {kind} {quantifier} {', '.join(['sales'] * count)}\n"
            result = emit_sql(tmp_path, _source(text, "mysql"), "mysql")
            assert result.code == code, (kind, quantifier, count)
            assert (b"takes at most 128 operands" in result.err) == bool(code)


def test_mysql_keeps_its_own_union_where_that_is_right(tmp_path: Path) -> None:
    """In the stored table of a UNION DISTINCT a lookup finds no NULL and a semijoin takes
    rows for one, and that UNION can keep -0.0 beside 0.0."""

    rates = "query d:\n    from sales\n    select region, n = rate\n\n"
    read = "query r:\n    from q\n    where n is None\n    select region\n"
    for body, name, own in (
        ("query q:\n    union distinct a, b\n", "q", True),
        ("query q:\n    union distinct a, b\n\n" + read, "r", False),
        ("query q:\n    union distinct c, c\n\n" + read, "r", False),
        (rates + "query q:\n    union distinct d, d\n", "q", False),
    ):
        sql = _mysql(tmp_path, _RIGHT + body, name)
        assert (" UNION DISTINCT " in sql, " GROUP BY " in sql) == (own, not own)


@pytest.mark.parametrize(
    ("operand", "read", "pushed"),
    (
        ("select id, n = id", "where n > 3", True),
        # The operand's own test keeps the rows out for which the value fails.
        ("where id != 0\n    select id, n = 10 / id", "where n > 3", False),
        ("where id != 0\n    select id, n = id", "where 10 / n > 3", False),
        (
            "let s = sales\n    left join s on sales.id == s.qty\n"
            "    select id = sales.id, n = s.id",
            "where n == id",
            False,
        ),
        # MySQL reads the ON of a `not any` as that of an outer JOIN.
        (
            "let s = sales\n    inner join s on sales.id == s.qty\n"
            "    where not any(s.id == e.id and s.qty == e.qty for e in sales)\n"
            "    select id = sales.id, n = coalesce(s.id, s.qty)",
            "where n == id",
            False,
        ),
        (
            "where any(sales.id == e.qty for e in sales)\n    select id, n = id",
            "where n > 3",
            True,
        ),
    ),
    ids=(
        "plain",
        "value that fails",
        "condition that fails",
        "outer JOIN",
        "not any",
        "any",
    ),
)
def test_mysql_pushes_no_condition_into_a_set_that_it_could_break(
    tmp_path: Path, operand: str, read: str, pushed: bool
) -> None:
    body = (
        f"table a:\n    from sales\n    {operand}\n\ntable r:\n    union all a, a\n\n"
        f"query q:\n    from r\n    {read}\n    select id\n"
    )
    result = emit_sql(tmp_path, _source(body, "mysql"), "mysql")
    sql = result.text.split("-- q\n", 1)[1]
    union = sql[sql.index("`r` AS (") :]
    assert ("LIMIT 18446744073709551615" in union[: union.index("\n)\n")]) is not pushed


def test_a_mysql_total_over_a_set_counts_the_digits_of_every_operand(
    tmp_path: Path,
) -> None:
    """A `sum` of an Int is a DECIMAL on MySQL, which a product with it could clamp."""

    body = (
        "table a:\n    from sales\n    select n = id\n\n"
        "table b:\n    from sales\n    group by region\n    select n = sum(id)\n\n"
        "table r:\n    union all a, {}\n\n"
        "query q:\n    from r\n    select x = n * 1.50\n"
    )
    checked = [
        "JSON_VALUE(" in _mysql(tmp_path, body.format(operand)) for operand in "ab"
    ]
    assert checked == [False, True]
    # The digits of the operands also say that this total stays within MySQL's 65.
    total = body.format("b").replace("x = n * 1.50", "x = sum(n * 1.50)")
    assert "SUM((`n` * 1.50))" in _mysql(tmp_path, total)


def test_a_check_over_a_set_reads_its_rows_on_every_target(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    body = (
        f"{_RIGHT}table r:\n    intersect distinct a, c\n\n"
        "check small:\n    from r\n    select region, n\n    ensure n < 9\n"
    )
    for target in ("postgres", "mysql", "sqlite"):
        path = tmp_path / f"{target}.pietto"
        path.write_text(_source(body, target))
        command = ["emit-sql", str(path), "--dialect", target, "--kind", "check"]
        assert cli.main(command) == 0, capsys.readouterr().err
        sql = capsys.readouterr().out
        assert "\0" not in sql
        assert ("HAVING" if target == "mysql" else "INTERSECT") in sql


def test_a_chain_of_sets_that_each_read_the_last_twice_compiles_at_once(
    tmp_path: Path,
) -> None:
    """MySQL SQL follows a condition through each operand, 2**40 ways here."""

    body = "table s0:\n    from sales\n    select id, region\n\n"
    for level in range(1, 41):
        last = f"s{level - 1}"
        body += f"table s{level}:\n    except distinct {last}, {last}\n\n"
    body += "query q:\n    from s40\n    where id == 3\n    select region\n"
    result = emit_sql(tmp_path, _source(body, "mysql"), "mysql")
    assert result.code == 1
    assert set(re.findall(rb"PIE-\w+", result.err)) == {b"PIE-B1000"}


def test_sqlite_types_a_None_column_nowhere(tmp_path: Path) -> None:
    sql = _emitted(tmp_path, _PADDED, "sqlite", "report")
    assert sql.count("NULL AS `nation`") >= 2


@pytest.mark.parametrize(
    ("kind", "quantifier"), tuple(product(("union", "except"), ("all", "distinct")))
)
def test_a_check_that_no_set_changes_says_nothing(kind: str, quantifier: str) -> None:
    assert _found(f"{_SIDES}query q:\n    {kind} {quantifier} a, b\n") == []

"""SQL identity and placement of local ANY generator filters."""

from __future__ import annotations

import re
from collections.abc import Callable
from pathlib import Path
from typing import Any

import pytest

import _pietto_cli_public as cli_public
from _pietto_sql_emission_document import MYSQL_HINT

_PREFIX = """shape Row:
    id: Int
    active: Bool | None
    id_key = unique(id)
shape Other:
    id: Int
    active: Bool | None
    threshold: Int
    id_key = unique(id)
source rows: Row = postgres.table("shop.rows")
source others: Other = postgres.table("shop.others")
relationship Matches(left: Row, right: Other):
    left.id == right.id and right.active
"""


def _sql(tmp_path: Path, body: str, warned: tuple[int, ...] = ()) -> Any:
    """`pietto emit-sql --dialect postgres --format json` of the program; `warned`
    holds the line of each PIE-S2385 that check reports, and the result keeps
    the other diagnostics and the artifacts."""

    cli_public.source(tmp_path, _PREFIX + body, "any-sql.pietto")
    run = cli_public.run(
        "emit-sql",
        "any-sql.pietto",
        "--dialect",
        "postgres",
        "--format",
        "json",
        cwd=tmp_path,
    )
    assert run.err == b""
    result = run.json
    warnings = [item for item in result["diagnostics"] if item["code"] == "PIE-S2385"]
    assert [
        (item["code"], item["severity"], item["location"]["line"]) for item in warnings
    ] == [("PIE-S2385", "warning", line) for line in warned], result["diagnostics"]
    result["diagnostics"] = [
        item for item in result["diagnostics"] if item not in warnings
    ]
    return result


@pytest.mark.parametrize("negative", (False, True))
def test_any_tail_sql_preserves_true_only_nullable_body(
    negative: bool, tmp_path: Path
) -> None:
    predicate = (
        "not " if negative else ""
    ) + "any(Matches(rows, candidate) for candidate in others)"
    generated = _sql(
        tmp_path,
        "query q:\n    from rows\n    where "
        + predicate
        + "\n    select:\n        id = rows.id\n",
    )
    assert generated["diagnostics"] == []
    text = generated["artifacts"][0]["sql"]
    assert "EXISTS (" in text
    assert "\nWHERE" in text
    assert '."active"' in text
    assert ("NOT" in text) is negative


def test_any_before_right_join_is_placed_in_right_on_not_final_where(
    tmp_path: Path,
) -> None:
    result = _sql(
        tmp_path,
        """query q:
    from rows
    where any(Matches(rows, candidate) for candidate in others)
    let after = others
    right join after on rows.id == after.id
    select:
        id = after.id
""",
    )
    assert result["diagnostics"] == []
    text = result["artifacts"][0]["sql"]
    right = text.index("RIGHT JOIN")
    exists = text.index("EXISTS (")
    assert right < exists
    assert "\nWHERE" not in text


def test_any_before_full_join_retains_the_existing_backend_boundary(
    tmp_path: Path,
) -> None:
    result = _sql(
        tmp_path,
        """query q:
    from rows
    where any(Matches(rows, candidate) for candidate in others)
    let after = others
    full join after on rows.id == after.id
    select:
        id = after.id
""",
        (18,),
    )
    assert result["artifacts"] == []
    assert [item["code"] for item in result["diagnostics"]] == ["PIE-B1000"]
    assert (
        "A SEMI or ANTI JOIN before FULL JOIN after"
        in result["diagnostics"][0]["message"]
    )


def test_any_tail_let_capture_renders_outer_value_not_local_same_named_field(
    tmp_path: Path,
) -> None:
    result = _sql(
        tmp_path,
        """query q:
    from rows
    let threshold = rows.id
    where any(candidate.id > threshold for candidate in others)
    select:
        id = rows.id
""",
    )
    assert result["diagnostics"] == []
    assert '."id" > "rows"."id"' in result["artifacts"][0]["sql"]


def test_not_any_and_any_of_not_keep_distinct_sql_three_valued_meanings(
    tmp_path: Path,
) -> None:
    negative_any = _sql(
        tmp_path,
        """query q:
    from rows
    where not any(Matches(rows, candidate) for candidate in others)
    select:
        id = rows.id
""",
    )
    negative_body = _sql(
        tmp_path,
        """query q:
    from rows
    where any(not Matches(rows, candidate) for candidate in others)
    select:
        id = rows.id
""",
    )
    assert negative_any["diagnostics"] == negative_body["diagnostics"] == []
    assert (
        "NOT" in negative_any["artifacts"][0]["sql"]
        and "EXISTS (" in negative_any["artifacts"][0]["sql"]
    )
    assert "NOT EXISTS (" not in negative_body["artifacts"][0]["sql"]
    assert "EXISTS (" in negative_body["artifacts"][0]["sql"]
    assert "NOT " in negative_body["artifacts"][0]["sql"]
    assert negative_any["artifacts"] != negative_body["artifacts"]


def test_any_select_and_tail_or_preserve_row_count_and_two_valued_truth(
    tmp_path: Path,
) -> None:
    import sqlite3

    result = _sql(
        tmp_path,
        """query q:
    from rows
    where rows.id == 1 or any(Matches(rows, candidate) for candidate in others)
    select:
        id = rows.id
        matched = any(Matches(rows, candidate) for candidate in others)
        absent = not any(Matches(rows, candidate) for candidate in others)
""",
    )
    assert result["diagnostics"] == []
    sql = result["artifacts"][0]["sql"]
    assert sql.count("EXISTS (") == 3
    with sqlite3.connect(":memory:") as database:
        database.execute("attach database ':memory:' as shop")
        database.execute("create table shop.rows(id integer, active boolean)")
        database.execute(
            "create table shop.others(id integer, active boolean, threshold integer)"
        )
        database.executemany(
            "insert into shop.rows values (?, ?)", ((1, None), (2, True), (3, False))
        )
        database.executemany(
            "insert into shop.others values (?, ?, ?)",
            ((1, None, 0), (2, True, 0), (2, True, 1)),
        )
        assert sorted(database.execute(sql).fetchall()) == [(1, 0, 1), (2, 1, 0)]


def test_any_on_is_scalar_and_keeps_current_target_inside_join_scope(
    tmp_path: Path,
) -> None:
    result = _sql(
        tmp_path,
        """query q:
    from rows
    let target = others
    left join target on any(candidate.id == target.id and candidate.id == rows.id for candidate in others)
    select:
        id = rows.id
""",
    )
    assert result["diagnostics"] == []
    sql = result["artifacts"][0]["sql"]
    assert sql.index("LEFT JOIN") < sql.index("EXISTS (")
    assert '"target"."id"' in sql and '"rows"."id"' in sql
    assert "\nWHERE" not in sql[: sql.index("EXISTS (")]


_HELD = "any(held.id == rows.id and held.active for held in others)"
_HELD_SQL = (
    "EXISTS (SELECT 1 FROM `shop`.`others` AS `_pietto_value_1` WHERE "
    "(`_pietto_value_1`.`id` = `rows`.`id`) AND `_pietto_value_1`.`active`)"
)


@pytest.mark.parametrize(
    ("on", "mysql"),
    [
        ("{any}", "{exists} <> 0"),
        ("t.id == 1 and {any}", "(`t`.`id` = 1) AND ({exists} <> 0)"),
        ("not (not {any})", "NOT (NOT ({exists} <> 0))"),
        (
            "not (not {any} or t.active)",
            "NOT ((NOT ({exists} <> 0)) OR `t`.`active`)",
        ),
        # An antijoin applies to the JOIN an equality that its subquery holds.
        ("not {any}", "NOT ({exists} <> 0)"),
        ("{any} or t.active", "{exists} OR `t`.`active`"),
        ("not (not {any} and t.active)", "NOT ((NOT {exists}) AND `t`.`active`)"),
        ("{any} == t.active", "{exists} = `t`.`active`"),
        (
            "(t.active if {any} else False)",
            "CASE WHEN {exists} THEN `t`.`active` ELSE FALSE END",
        ),
    ],
)
@pytest.mark.parametrize("kind", ("left", "right", "inner"))
def test_mysql_compares_an_existence_test_of_an_outer_join_on_with_zero(
    tmp_path: Path, kind: str, on: str, mysql: str
) -> None:
    """MySQL makes a semijoin of an existence test that holds whenever the ON does, and
    inside an outer JOIN drops its other conditions or repeats rows. `<> 0` prevents it;
    an INNER JOIN and PostgreSQL keep the bare test."""
    body = (
        f"query q:\n    from rows\n    let t = others\n"
        f"    {kind} join t on {on.format(any=_HELD)}\n    select id = rows.id\n"
    )
    sql = {
        dialect: cli_public.emit_sql(
            tmp_path,
            (_PREFIX + body).replace("postgres.table", f"{dialect}.table"),
            dialect,
            "--format",
            "json",
        ).json["artifacts"][0]["sql"]
        for dialect in ("postgres", "mysql")
    }
    bare = mysql.replace("{exists} <> 0", "{exists}").replace("({exists})", "{exists}")
    want = mysql if kind != "inner" else bare
    line = sql["mysql"].splitlines()[-1]
    assert line.split(" ON ")[1] == want.format(exists=_HELD_SQL)
    assert sql["postgres"].splitlines()[-1].replace('"', "`").split(" ON ")[1] == (
        bare.format(exists=_HELD_SQL)
    )


# A later JOIN keeps a WHERE before it as a semi or anti JOIN.
_LATER = "    inner join others on others.id == rows.id\n    where any(o.id == rows.id for o in others)"


@pytest.mark.parametrize(
    ("where", "compared"),
    [
        ("any(o.id > 1 for o in others) and any(o.id == rows.id for o in others)", 1),
        ("any(o.id == rows.id for o in others) and any(o.id > 1 for o in rows)", 1),
        (
            "not any(o.id > 1 for o in others) and any(o.id == rows.id for o in others)",
            0,
        ),
        ("any(o.id > 1 for o in others) or rows.id > 2", 0),
        ("any(o.id == rows.id for o in others)", 0),
        (f"any(o.id > 1 for o in others)\n{_LATER}", 1),
        (
            f"any(o.id > 1 and any(p.id == o.id for p in rows) for o in others)\n{_LATER}",
            1,
        ),
        (f"any(o.id == rows.id for o in others)\n{_LATER}", 0),
        (f"not any(o.id > 1 for o in others)\n{_LATER}", 0),
    ],
)
def test_mysql_compares_an_any_that_reads_no_outer_row_with_zero(
    tmp_path: Path, where: str, compared: int
) -> None:
    """Beside the semijoin of a test that reads no field of the row it tests, MySQL
    drops the conditions of the other semijoins of the same WHERE."""
    source = f"{_PREFIX}query q:\n    from rows\n    where {where}\n    select id = rows.id\n"
    sql = {
        dialect: cli_public.emit_sql(
            tmp_path,
            source.replace("postgres.table", f"{dialect}.table"),
            dialect,
        ).text
        for dialect in ("postgres", "mysql")
    }
    assert sql["mysql"].count(") <> 0") == compared
    assert ") <> 0" not in sql["postgres"]


_INNER = "inner join b on b.id == rows.id and {any}"
_LEFT = "left join b on b.id == rows.id"


@pytest.mark.parametrize(
    ("steps", "compared"),
    [
        # The ON of an INNER JOIN that a later RIGHT or FULL JOIN NULL-extends.
        ([_INNER, "right join c on c.id == rows.id"], 1),
        ([_INNER, "full join c on c.id == rows.id"], 2),
        ([_INNER, "left join c on c.id == rows.id"], 0),
        # A filter that a RIGHT JOIN takes into its ON, or that stays in WHERE.
        (["where {any}", _LEFT, "right join c on c.id == rows.id"], 1),
        (["where not {any}", _LEFT, "right join c on c.id == rows.id"], 1),
        (["where {any}", _LEFT, "left join c on c.id == rows.id"], 0),
    ],
)
def test_mysql_compares_each_existence_test_that_an_outer_join_holds(
    tmp_path: Path, steps: list[str], compared: int
) -> None:
    body = "".join(f"    {step}\n" for step in steps).format(any=_HELD)
    source = (
        f"{_PREFIX}query q:\n    from rows\n    let b = others\n    let c = others\n"
        f"{body}    select id = rows.id, other = c.id\n"
    )
    sql = cli_public.emit_sql(
        tmp_path, source.replace("postgres.table", "mysql.table"), "mysql"
    ).text
    assert sql.count("EXISTS (SELECT 1 ") == max(compared, 1)
    assert sql.count(") <> 0") == compared


_READS = (
    "table held:\n    from rows\n    where {any}\n    select id{tail}\n"
    "table pair:\n    from others\n    let h = held\n    inner join h on h.id == others.id\n"
    "    select id = others.id, other = h.id\n"
    "query q:\n    from others\n    let x = {read}\n    {join}\n"
    "    select id = others.id, other = x.id\n"
)


@pytest.mark.parametrize(
    ("read", "join", "tail", "compared"),
    [
        ("held", "left join x on x.id == others.id", "", True),
        ("pair", "left join x on x.id == others.id", "", True),
        ("held", "inner join x on x.id == others.id", "", False),
        ("held", "right join x on x.id == others.id", "", False),
        # MySQL keeps a relation with a LIMIT as a table of its own.
        (
            "held",
            "left join x on x.id == others.id",
            "\n    order by id\n    limit 3",
            False,
        ),
    ],
)
def test_mysql_compares_the_tests_of_a_relation_that_an_outer_join_extends(
    tmp_path: Path, read: str, join: str, tail: str, compared: bool
) -> None:
    """MySQL merges the CTE of `held` into its reader, where an outer JOIN holds its WHERE."""
    source = _PREFIX + _READS.format(any=_HELD, read=read, join=join, tail=tail)
    artifacts = cli_public.emit_sql(
        tmp_path,
        source.replace("postgres.table", "mysql.table"),
        "mysql",
        "--format",
        "json",
    ).json["artifacts"]
    held, pair, query = (item["sql"] for item in artifacts)
    assert ") <> 0" not in held + pair
    assert query.count(f"WHERE {_HELD_SQL} <> 0") == compared
    assert query.count("EXISTS (SELECT 1 ") == 1


def test_nested_any_let_capture_and_shadow_keep_exact_sql_aliases(
    tmp_path: Path,
) -> None:
    import sqlite3

    result = _sql(
        tmp_path,
        """query q:
    let base = rows
    from base
    let floor = base.id + 1
    select:
        id = base.id
        matched = any(any(nested_row.id == parent_row.id and nested_row.threshold >= floor for nested_row in others) for parent_row in others)
        shadowed = any(base.threshold >= floor for base in others)
""",
    )
    assert result["diagnostics"] == []
    sql = result["artifacts"][0]["sql"]
    assert 'AS "base"' in sql and '"base"."id"' in sql
    with sqlite3.connect(":memory:") as database:
        database.execute("attach database ':memory:' as shop")
        database.execute("create table shop.rows(id integer, active boolean)")
        database.execute(
            "create table shop.others(id integer, active boolean, threshold integer)"
        )
        database.executemany(
            "insert into shop.rows values (?, ?)", ((1, True), (4, False))
        )
        database.execute("insert into shop.others values (7, NULL, 3)")
        assert sorted(database.execute(sql).fetchall()) == [(1, 1, 1), (4, 0, 0)]


def test_any_unknown_predicate_and_not_any_have_distinct_sql_truth(
    tmp_path: Path,
) -> None:
    import sqlite3

    result = _sql(
        tmp_path,
        """query q:
    from rows
    select:
        unknown_value = any(candidate.active for candidate in others)
        absent = not any(candidate.active for candidate in others)
        negated_body = any(not candidate.active for candidate in others)
        literal_unknown = any(None for candidate in others)
""",
    )
    assert result["diagnostics"] == []
    with sqlite3.connect(":memory:") as database:
        database.execute("attach database ':memory:' as shop")
        database.execute("create table shop.rows(id integer, active boolean)")
        database.execute(
            "create table shop.others(id integer, active boolean, threshold integer)"
        )
        database.execute("insert into shop.rows values (1, NULL)")
        database.execute("insert into shop.others values (1, NULL, 0)")
        assert database.execute(result["artifacts"][0]["sql"]).fetchall() == [
            (0, 1, 0, 0)
        ]


def test_any_derived_iterator_cte_dependency_is_emitted_before_reader(
    tmp_path: Path,
) -> None:
    result = _sql(
        tmp_path,
        """query q:
    from rows
    select:
        matched = any(candidate.id == rows.id for candidate in later)
table later:
    from others
    select:
        id = others.id
""",
    )
    assert result["diagnostics"] == []
    sql = result["artifacts"][0]["sql"]
    assert '"later" AS (' in sql and 'FROM "later" AS' in sql


def test_scalar_wrapper_duplicates_each_any_sql_occurrence(tmp_path: Path) -> None:
    result = _sql(
        tmp_path,
        """def Twice(value: Bool) -> Bool | None:
    return value and value
query q:
    from rows
    select:
        duplicated = Twice(any(Matches(rows, candidate) for candidate in others))
""",
    )
    assert result["diagnostics"] == []
    assert result["artifacts"][0]["sql"].count("EXISTS (") == 2


_LATER = """table later:
    from others
    select:
        id = others.id
"""


def _hiding(name: str, cte: str, table: str) -> str:
    return (
        f"PostgreSQL SQL emission is not implemented for RelationIR: {name}. "
        f"Its SQL defines relation {cte} as a CTE, which would hide "
        f"table {table} read in the same SQL; rename the relation or read the "
        "table with its schema"
    )


# A CTE takes the place of a same-named table read without a schema in the
# CTEs after it and in the main SELECT; emitting it would read the CTE's rows.
@pytest.mark.parametrize(
    ("body", "refused", "emitted"),
    (
        pytest.param(
            'source shadowed: Row = postgres.table("later")\n'
            + _LATER
            + """query q:
    from shadowed
    select:
        id = shadowed.id
        matched = any(candidate.id == shadowed.id for candidate in later)
""",
            (("q", 19, "later", "later"),),
            ("later",),
            id="main-from",
        ),
        pytest.param(
            'source shadowed: Row = postgres.table("later")\n'
            + _LATER
            + """query q:
    from rows
    select:
        id = rows.id
        a = any(candidate.id == rows.id for candidate in later)
        b = any(other.id == rows.id for other in shadowed)
""",
            (("q", 19, "later", "later"),),
            ("later",),
            id="any-over-source",
        ),
        pytest.param(
            'source shadowed: Row = postgres.table("later")\n'
            + _LATER
            + """query q:
    from rows
    inner join shadowed on shadowed.id == rows.id
    select:
        id = rows.id
        matched = any(candidate.id == rows.id for candidate in later)
""",
            (("q", 19, "later", "later"),),
            ("later",),
            id="join-input",
        ),
        pytest.param(
            """source shadowed: Row = postgres.table("prior")
table prior:
    from others
    select:
        id = others.id
table later:
    from others
    where any(p.id == others.id for p in prior) and any(seen.id == others.id for seen in shadowed)
    select:
        id = others.id
query q:
    from rows
    select:
        id = rows.id
        matched = any(candidate.id == rows.id for candidate in later)
""",
            (("later", 19, "prior", "prior"), ("q", 24, "prior", "prior")),
            ("prior",),
            id="later-cte-body",
        ),
        pytest.param(
            """source shadowed: Row = postgres.table("later")
table later:
    from shadowed
    where shadowed.active
    select:
        id = shadowed.id
query q:
    from shadowed
    select:
        id = shadowed.id
        matched = any(candidate.id == shadowed.id for candidate in later)
""",
            (("q", 20, "later", "later"),),
            ("later",),
            id="relation-named-like-its-table",
        ),
    ),
)
def test_any_dependency_cte_never_hides_a_table_read_without_a_schema(
    body: str,
    refused: tuple[tuple[str, int, str, str], ...],
    emitted: tuple[str, ...],
    tmp_path: Path,
) -> None:
    result = _sql(tmp_path, body, tuple(line for _name, line, _cte, _table in refused))
    assert [
        (
            item["code"],
            item["message"],
            item["location"]["path"],
            item["location"]["line"],
            item["location"]["column"],
        )
        for item in result["diagnostics"]
    ] == [
        ("PIE-B1000", _hiding(name, cte, table), "any-sql.pietto", line, 1)
        for name, line, cte, table in refused
    ]
    assert tuple(artifact["name"] for artifact in result["artifacts"]) == emitted


# The CTE's own body and a table named with its schema still read the table.
@pytest.mark.parametrize(
    ("body", "sql"),
    (
        pytest.param(
            """source shadowed: Row = postgres.table("later")
table later:
    from shadowed
    where shadowed.active
    select:
        id = shadowed.id
query q:
    from rows
    select:
        id = rows.id
        matched = any(candidate.id == rows.id for candidate in later)
""",
            '''WITH "later" AS (
SELECT
    "shadowed"."id" AS "id"
FROM "later" AS "shadowed"
WHERE "shadowed"."active"
)
SELECT
    "rows"."id" AS "id",
    EXISTS (SELECT 1 FROM "later" AS "_pietto_value_1" WHERE "_pietto_value_1"."id" = "rows"."id") AS "matched"
FROM "shop"."rows" AS "rows"''',
            id="own-body",
        ),
        pytest.param(
            'source shadowed: Row = postgres.table("shop.later")\n'
            + _LATER
            + """query q:
    from shadowed
    select:
        id = shadowed.id
        matched = any(candidate.id == shadowed.id for candidate in later)
""",
            '''WITH "later" AS (
SELECT
    "others"."id" AS "id"
FROM "shop"."others" AS "others"
)
SELECT
    "shadowed"."id" AS "id",
    EXISTS (SELECT 1 FROM "later" AS "_pietto_value_1" WHERE "_pietto_value_1"."id" = "shadowed"."id") AS "matched"
FROM "shop"."later" AS "shadowed"''',
            id="schema-qualified",
        ),
    ),
)
def test_any_dependency_cte_keeps_reads_it_cannot_hide(
    body: str, sql: str, tmp_path: Path
) -> None:
    result = _sql(tmp_path, body)
    assert result["diagnostics"] == []
    assert [artifact["name"] for artifact in result["artifacts"]] == ["later", "q"]
    assert result["artifacts"][1]["sql"] == sql


def test_an_any_chain_operand_emits_the_exists_of_each_comparison(
    tmp_path: Path,
) -> None:
    """``a == any(...) == c`` reads its inner ANY in both comparisons, each its
    own occurrence, so it emits the SQL of the comparisons written out."""
    test = "any(Matches(rows, candidate) for candidate in others)"
    chain, written = (
        _sql(tmp_path, f"query q:\n    from rows\n    select:\n        x = {value}\n")
        for value in (
            f"False == {test} == True",
            f"False == {test} and {test} == True",
        )
    )
    assert chain["diagnostics"] == written["diagnostics"] == []
    assert chain["artifacts"][0]["sql"] == written["artifacts"][0]["sql"]
    assert chain["artifacts"][0]["sql"].count("EXISTS (") == 2


_SOURCES = (
    "shape Row:\n    id: Int\n    price: Int\n    id_key = unique(id)\n"
    'source items: Row = {d}.table("items")\n'
    'source orders: Row = {d}.table("orders")\n'
)
_USER_SOURCE = 'source {u}: Row = {d}.table("items")\n'
_GENERATED = re.compile(
    r"_pietto_value_\d+|_pietto_any_\d+|__pietto_qualify(?:\d+|_\d+)?", re.IGNORECASE
)
# Each generator, by the name it takes in a statement with no user name in
# its way: a program with a user name `{u}`, and the pattern of the names it
# generates there.
_GENERATORS = {
    # The EXISTS alias of an `any(...)` value.
    "_pietto_value_1": (
        _USER_SOURCE + "query q:\n    from {u}\n"
        "    where any(o.price == {u}.price for o in orders)\n"
        "    select:\n        id\n",
        r"_pietto_value_\d+",
    ),
    # The alias of the hidden SEMI JOIN input of an `any(...)` before a JOIN.
    "_pietto_any_1": (
        _USER_SOURCE + "query q:\n    from {u}\n"
        "    where any(o.price == {u}.price for o in orders)\n"
        "    let x = orders\n    inner join x on x.id == {u}.id\n"
        "    select:\n        id = {u}.id\n",
        r"_pietto_any_\d+",
    ),
    # A QUALIFY port, beside an output of its name.
    "__pietto_qualify_0": (
        "query q:\n    from items\n"
        "    let has = any(o.price == items.price for o in orders)\n"
        "    select:\n        id\n        {u} = price\n"
        "        rn = row_number() window(order by id)\n"
        "    qualify:\n        rn <= 3 and has\n",
        r"__pietto_qualify_\d+",
    ),
    # The QUALIFY derived table, beside an input of its name.
    "__pietto_qualify": (
        _USER_SOURCE + "query q:\n    from {u}\n"
        "    let has = any(o.price == {u}.price for o in orders)\n"
        "    select:\n        id\n        rn = row_number() window(order by id)\n"
        "    qualify:\n        rn <= 3 and has\n",
        r"__pietto_qualify\d*",
    ),
}


@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
@pytest.mark.parametrize("spelling", (str, str.upper, str.title))
@pytest.mark.parametrize("generated", tuple(_GENERATORS))
def test_no_generated_name_equals_a_user_name_in_any_case(
    generated: str, spelling: Callable[[str], str], dialect: str, tmp_path: Path
) -> None:
    """MySQL compares aliases and column names without case, so a name Pietto
    generates that a user name spells in another case would capture it."""

    user = spelling(generated)
    program, own = _GENERATORS[generated]
    result = cli_public.emit_sql(
        tmp_path,
        (_SOURCES + program).format(u=user, d=dialect),
        dialect,
        "--format",
        "json",
    ).json
    quote = '"' if dialect == "postgres" else "`"
    assert (result["ok"], result["diagnostics"]) == (True, []), result
    sql = result["artifacts"][-1]["sql"]
    names = set(re.findall(f"{quote}([^{quote}]+){quote}", sql)) - {user}
    assert any(re.fullmatch(own, name) for name in names), sql
    assert not any(
        _GENERATED.fullmatch(name) and name.casefold() == user.casefold()
        for name in names
    ), sql


_RELATION_ANY = """shape Order:
    id: Int
    customer_id: Int | None
    paid: Bool
shape Customer:
    id: Int
source orders: Order = {target}.table("shop.orders")
source customers: Customer = {target}.table("shop.customers")
query relation_any_where:
    from customers
    where any(o.customer_id == customers.id for o in orders)
    select id
query relation_not_any_where:
    from customers
    where not any(o.customer_id == customers.id and o.paid for o in orders)
    select id
query self_any_ungrouped:
    from orders
    where any(o.customer_id == orders.customer_id and o.id != orders.id for o in orders)
    select id
"""


@pytest.mark.parametrize(
    ("target", "quote"),
    [("postgres", '"'), ("mysql", "`")],
)
def test_relation_any_sql_is_unchanged_beside_generator_calls(
    target: str, quote: str, tmp_path: Path
) -> None:
    """`for o in orders` in `any(...)` is still the whole relation, with the
    bytes of the Gate 0 probe that preceded the generator grammar."""

    result = cli_public.emit_sql(
        tmp_path, _RELATION_ANY.format(target=target), target, "--format", "json"
    ).json

    q = quote
    select = f"SELECT {MYSQL_HINT}" if target == "mysql" else "SELECT"
    assert (result["ok"], result["diagnostics"]) == (True, [])
    assert [artifact["sql"] for artifact in result["artifacts"]] == [
        f"{select}\n    {q}id{q} AS {q}id{q}\nFROM {q}shop{q}.{q}customers{q} AS "
        f"{q}customers{q}\nWHERE EXISTS (SELECT 1 FROM {q}shop{q}.{q}orders{q} AS "
        f"{q}_pietto_value_1{q} WHERE {q}_pietto_value_1{q}.{q}customer_id{q} = "
        f"{q}customers{q}.{q}id{q})",
        f"{select}\n    {q}id{q} AS {q}id{q}\nFROM {q}shop{q}.{q}customers{q} AS "
        f"{q}customers{q}\nWHERE NOT EXISTS (SELECT 1 FROM {q}shop{q}.{q}orders{q} "
        f"AS {q}_pietto_value_2{q} WHERE ({q}_pietto_value_2{q}.{q}customer_id{q} = "
        f"{q}customers{q}.{q}id{q}) AND {q}_pietto_value_2{q}.{q}paid{q})",
        f"{select}\n    {q}id{q} AS {q}id{q}\nFROM {q}shop{q}.{q}orders{q} AS "
        f"{q}orders{q}\nWHERE EXISTS (SELECT 1 FROM {q}shop{q}.{q}orders{q} AS "
        f"{q}_pietto_value_3{q} WHERE ({q}_pietto_value_3{q}.{q}customer_id{q} = "
        f"{q}orders{q}.{q}customer_id{q}) AND ({q}_pietto_value_3{q}.{q}id{q} <> "
        f"{q}orders{q}.{q}id{q}))",
    ]

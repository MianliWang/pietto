"""Subtotals and totals of single files: the rows that every target gives, and its SQL."""

from __future__ import annotations

import itertools
from pathlib import Path
import re
import sqlite3
import time
from typing import Any

import pytest

import _pietto_cli_public as cli

Row = tuple[Any, ...]
SHAPE = """\
shape Sale:
    id: Int
    region: Text
    nation: Text | None
    channel: Int | None
    qty: Int | None
    ok: Bool
    sale_key = unique(id)

source sales: Sale = {target}.table("sales")

"""
# id, region, nation, channel, qty, ok
ROWS: list[Row] = [
    (1, "EAST", "ALPHA", 1, 10, True),
    (2, "EAST", "ALPHA", 2, 10, False),
    (3, "EAST", "BETA", None, 5, True),
    (4, "EAST", None, 1, 4, True),
    (5, "WEST", "GAMMA", 1, 7, True),
    (6, "WEST", None, None, None, True),
]
COLUMNS: tuple[str, ...] = ("id", "region", "nation", "channel", "qty", "ok")
FORMS: dict[str, tuple[tuple[str, ...], list[tuple[str, ...]]]] = {
    "rollup(region, nation)": (
        ("region", "nation"),
        [("region", "nation"), ("region",), ()],
    ),
    "cube(region, channel)": (
        ("region", "channel"),
        [("region", "channel"), ("region",), ("channel",), ()],
    ),
    "grouping sets((region, nation), (channel), ())": (
        ("region", "nation", "channel"),
        [("region", "nation"), ("channel",), ()],
    ),
    "region, rollup(nation, channel)": (
        ("region", "nation", "channel"),
        [("region", "nation", "channel"), ("region", "nation"), ("region",)],
    ),
    "rollup(region), rollup(channel)": (
        ("region", "channel"),
        [("region", "channel"), ("region",), ("channel",), ()],
    ),
}
AGGREGATES = """\
        orders = count()
        known = count(qty)
        total = sum(qty)
        least = min(qty)
        kinds = count_distinct(nation)
        late = sum(1 for o in group if o.qty > 5)
        some = any(not o.ok for o in group)
        each = all(o.ok for o in group)
"""


def oracle(
    keys: tuple[str, ...], sets: list[tuple[str, ...]], rows: list[Row]
) -> list[Row]:
    """The definition: the plain groups of every set, and one row for the empty set."""
    named: list[dict[str, Any]] = [dict(zip(COLUMNS, row, strict=True)) for row in rows]
    found: list[Row] = []
    for chosen in sets:
        groups: dict[Row, list[dict[str, Any]]] = {} if chosen else {(): []}
        for row in named:
            groups.setdefault(tuple(row[key] for key in chosen), []).append(row)
        for values, group in groups.items():
            shown = dict(zip(chosen, values, strict=True))
            quantities = [row["qty"] for row in group if row["qty"] is not None]
            level = 0
            for key in keys:
                level = level * 2 + (key not in chosen)
            found.append(
                (
                    *(shown.get(key) for key in keys),
                    *(int(key not in chosen) for key in keys),
                    level,
                    len(group),
                    len(quantities),
                    sum(quantities),
                    min(quantities, default=None),
                    len({row["nation"] for row in group} - {None}),
                    sum(quantity > 5 for quantity in quantities),
                    int(any(not row["ok"] for row in group)),
                    int(all(row["ok"] for row in group)),
                )
            )
    return found


def query(form: str, keys: tuple[str, ...], where: str = "") -> str:
    shown = "".join(f"        {key}\n" for key in keys)
    flags = "".join(f"        no_{key} = grouping({key})\n" for key in keys)
    return (
        f"query q:\n    from sales\n{where}    group by {form}\n    select:\n{shown}"
        f"{flags}        level = grouping_id({', '.join(keys)})\n{AGGREGATES}"
    )


def sqlite_rows(statement: str, rows: list[Row] = ROWS) -> list[Row]:
    database = sqlite3.connect(":memory:")
    database.execute(
        "CREATE TABLE sales (id INTEGER, region TEXT, nation TEXT, channel INTEGER,"
        " qty INTEGER, ok INTEGER)"
    )
    database.executemany("INSERT INTO sales VALUES (?, ?, ?, ?, ?, ?)", rows)
    found = database.execute(statement).fetchall()
    database.close()
    return found


def emitted(directory: Path, target: str, body: str) -> str:
    result = cli.emit_sql(directory, SHAPE.format(target=target) + body, target)
    assert result.code == 0, result
    text = result.text
    # `-- query q` heads the statement of the query.
    return text[text.rindex("-- ") :].split("\n", 1)[1].strip().removesuffix(";")


@pytest.mark.parametrize("form", FORMS)
@pytest.mark.parametrize("rows", [ROWS, []], ids=["rows", "no rows"])
def test_each_form_has_the_rows_of_its_sets(
    tmp_path: Path, form: str, rows: list[Row]
) -> None:
    keys, sets = FORMS[form]
    statement = emitted(tmp_path, "sqlite", query(form, keys))
    assert sorted(sqlite_rows(statement, rows), key=repr) == sorted(
        oracle(keys, sets, rows), key=repr
    )


def test_a_where_that_leaves_no_row_leaves_the_total(tmp_path: Path) -> None:
    body = query("rollup(region)", ("region",), "    where id > 100\n")
    assert sqlite_rows(emitted(tmp_path, "sqlite", body)) == [
        (None, 1, 1, 0, 0, 0, None, 0, 0, 0, 1)
    ]


CROSSTAB = """\
query crosstab:
    from sales
    group by cube(region, channel)
    select:
        region_label = region if not grouping(region) else "All regions"
        level = grouping_id(region, channel)
        total = sum(qty)
        orders = count()
    having orders > 1
    order by level, region_label, total
"""


def test_labels_and_having_read_the_groups_of_every_set(tmp_path: Path) -> None:
    assert sqlite_rows(emitted(tmp_path, "sqlite", CROSSTAB)) == [
        ("EAST", 0, 14, 2),
        ("EAST", 1, 29, 4),
        ("WEST", 1, 7, 2),
        ("All regions", 2, 5, 2),
        ("All regions", 2, 21, 3),
        ("All regions", 3, 36, 6),
    ]


def test_a_constant_key_is_none_in_its_total_and_its_value_is_no_key(
    tmp_path: Path,
) -> None:
    """`one` is None where a row totals it, in every value; the number 1 is 1 in each row."""
    body = """\
query q:
    from sales
    let one = 1
    group by rollup(region, one)
    select:
        region
        off = grouping(one)
        named = count() + one
        plain = count() + 1
        filled = coalesce(one, 5)
    having count() + 1 > 1 and (grouping(one) or one == 1)
"""
    rows = sqlite_rows(emitted(tmp_path, "sqlite", body))
    assert sorted(rows, key=repr) == [
        ("EAST", 0, 5, 5, 1),
        ("EAST", 1, None, 5, 5),
        ("WEST", 0, 3, 3, 1),
        ("WEST", 1, None, 3, 5),
        (None, 1, None, 7, 5),
    ]


def test_a_key_that_other_keys_give_is_read_by_its_name_alone(tmp_path: Path) -> None:
    """Where a row totals `unnamed` and not `nation`, `nation is None` still has its value."""
    body = """\
query q:
    from sales
    let unnamed = nation is None
    group by rollup(nation), rollup(unnamed)
    select:
        nation
        named = unnamed
        written = nation is None and not grouping(nation)
        rows = count()
    having not grouping(nation) and grouping(unnamed)
"""
    assert sorted(sqlite_rows(emitted(tmp_path, "sqlite", body)), key=repr) == [
        ("ALPHA", None, 0, 2),
        ("BETA", None, 0, 1),
        ("GAMMA", None, 0, 1),
        (None, None, 1, 2),
    ]


@pytest.mark.parametrize(
    ("low", "lets"),
    [
        ("channel", "    let more = channel + 1\n"),
        ("low", "    let low = abs(channel)\n    let more = abs(channel) + 1\n"),
    ],
    ids=["a field", "a computed key"],
)
def test_a_value_with_the_formula_of_a_key_reads_the_key_below_it(
    tmp_path: Path, low: str, lets: str
) -> None:
    """In a subtotal over `more` that column is None, and `low + 1` is not, wherever it stands."""
    body = f"""\
query q:
    from sales
{lets}    group by rollup({low}, more)
    select:
        {low}
        more
        off = grouping(more)
        up = {low} + 1
        twice = 0 if grouping({low}) else ({low} + 1) * 2
        beside = count() window(partition by {low} + 1)
        rows = count()
    having {low} + 1 > 1 or grouping({low})
"""
    assert sorted(sqlite_rows(emitted(tmp_path, "sqlite", body)), key=repr) == [
        (1, 2, 0, 2, 4, 2, 3),
        (1, None, 1, 2, 4, 2, 3),
        (2, 3, 0, 3, 6, 2, 1),
        (2, None, 1, 3, 6, 2, 1),
        (None, None, 1, None, 0, 1, 6),
    ]
    for target in ("postgres", "mysql"):
        assert "more" in emitted(tmp_path, target, body)


def test_a_total_comes_after_its_groups_as_none_comes_last(tmp_path: Path) -> None:
    body = """\
query q:
    from sales
    group by rollup(region, nation)
    select:
        region
        all_nations = grouping(nation)
        nation
        total = sum(qty)
    order by region, all_nations, nation
"""
    assert sqlite_rows(emitted(tmp_path, "sqlite", body)) == [
        ("EAST", 0, "ALPHA", 20),
        ("EAST", 0, "BETA", 5),
        ("EAST", 0, None, 4),
        ("EAST", 1, None, 29),
        ("WEST", 0, "GAMMA", 7),
        ("WEST", 0, None, 0),
        ("WEST", 1, None, 7),
        (None, 1, None, 36),
    ]


def test_a_flag_under_a_plain_group_by_is_a_constant(tmp_path: Path) -> None:
    body = """\
query q:
    from sales
    group by region
    select region, off = grouping(region), level = grouping_id(region), n = count()
    order by region
"""
    for target in ("postgres", "mysql", "sqlite"):
        statement = emitted(tmp_path, target, body)
        assert "GROUPING" not in statement
    assert sqlite_rows(statement) == [("EAST", 0, 0, 4), ("WEST", 0, 0, 2)]


@pytest.mark.parametrize(
    ("form", "plain"),
    [
        ("grouping sets((region, nation))", "region, nation"),
        ("grouping sets((nation, region))", "nation, region"),
    ],
)
@pytest.mark.parametrize("target", ["postgres", "mysql", "sqlite"])
def test_one_set_is_the_plain_group_by(
    tmp_path: Path, target: str, form: str, plain: str
) -> None:
    body = "query q:\n    from sales\n    group by {}\n    select region, nation, n = count()\n"
    assert emitted(tmp_path, target, body.format(form)) == emitted(
        tmp_path, target, body.format(plain)
    )


@pytest.mark.parametrize(
    ("form", "clause"),
    [
        ("rollup(region, nation)", 'ROLLUP ("region", "nation")'),
        ("cube(region, nation)", 'CUBE ("region", "nation")'),
        (
            "grouping sets((region, nation), (nation))",
            'GROUPING SETS ( ("region", "nation"), ("nation") )',
        ),
        (
            "region, rollup(nation)",
            'GROUPING SETS ( ("region", "nation"), ("region") )',
        ),
    ],
)
def test_postgresql_has_the_clause_itself(
    tmp_path: Path, form: str, clause: str
) -> None:
    body = f"query q:\n    from sales\n    group by {form}\n    select region, off = grouping(nation), n = count()\n"
    words = " ".join(emitted(tmp_path, "postgres", body).split())
    assert f"GROUP BY {clause}" in words
    # `grouping sets((region, nation), (nation))` totals no nation.
    assert ('(GROUPING("nation") = 1) AS' in words) is ("(nation))" != form[-9:])


@pytest.mark.parametrize(
    ("form", "rollups", "guards", "selects", "empty"),
    [
        ("rollup(region, nation)", 1, 1, 1, 1),
        ("cube(region, nation)", 1, 1, 2, 1),
        ("grouping sets((region, nation), (region))", 1, 0, 1, 1),
        ("grouping sets((region), (nation))", 0, 0, 2, 0),
        ("grouping sets((region, nation), (region), (channel))", 1, 0, 2, 0),
        ("cube(region, nation, channel)", 3, 1, 3, 1),
    ],
)
def test_mysql_has_the_fewest_rollups_and_the_total_of_no_row(
    tmp_path: Path, form: str, rollups: int, guards: int, selects: int, empty: int
) -> None:
    """MySQL reads one row of a derived table with WITH ROLLUP over an input that it knows to be one
    row, so that no rollup is all of one: a SELECT of no row stands beside it under UNION ALL."""
    body = f"query q:\n    from sales\n    group by {form}\n    select region, off = grouping(region), n = count()\n"
    statement = emitted(tmp_path, "mysql", body)
    assert statement.count("WITH ROLLUP") == rollups
    assert statement.count("LEFT JOIN") == guards
    assert statement.count("UNION ALL") == selects - 1 + empty
    assert statement.count("NULL\nHAVING COUNT(*) = 0") == empty
    # A condition of the reader stays above the totals.
    assert "LIMIT 18446744073709551615" in statement


@pytest.mark.parametrize("count", [8, 9])
def test_at_most_256_sets(tmp_path: Path, count: int) -> None:
    names = [f"k{at}" for at in range(count)]
    fields = "".join(f"    {name}: Int\n" for name in names)
    text = (
        f'shape Wide:\n{fields}\nsource wide: Wide = sqlite.table("wide")\n\n'
        f"query q:\n    from wide\n    group by cube({', '.join(names)})\n    select n = count()\n"
    )
    result = cli.emit_sql(tmp_path, text, "sqlite")
    if count == 8:
        assert result.code == 0, result
        assert result.text.count("UNION ALL") == 255
        return
    assert result.code == 1
    assert b"PIE-S2394" in result.err
    assert b"of 9 keys expands to 512 grouping sets" in result.err


def test_the_oracle_multiplies_items() -> None:
    """The table of `FORMS` against the rule: each item's sets times those of the next."""
    rollup = [("nation", "channel"), ("nation",), ()]
    assert FORMS["region, rollup(nation, channel)"][1] == [
        ("region", *s) for s in rollup
    ]
    pairs = itertools.product([("region",), ()], [("channel",), ()])
    assert FORMS["rollup(region), rollup(channel)"][1] == [a + b for a, b in pairs]


def test_a_sum_without_a_value_is_zero(tmp_path: Path) -> None:
    """In a query with one set a `sum` over None alone stays None, in one with several it is 0."""
    body = "query q:\n    from sales\n    where qty is None\n    group by {}\n    select region, total = sum(qty)\n"
    several = emitted(tmp_path, "sqlite", body.format("rollup(region)"))
    assert sqlite_rows(several) == [("WEST", 0), (None, 0)]


def test_a_sum_over_a_set_operation_is_a_duration(tmp_path: Path) -> None:
    """The second operand alone says of which type the zero is."""
    body = (
        "table idle:\n    from sales\n    select region, spent = None\n\n"
        "table busy:\n    from sales\n    select region, spent = hours(qty)\n\n"
        "table both:\n    union all idle, busy\n\n"
        "query q:\n    from both\n    where region == {}\n    group by rollup(region)\n"
        "    select region, total = sum(spent)\n"
    )
    west = emitted(tmp_path, "sqlite", body.format('"WEST"'))
    hours = 7 * 3_600_000_000
    assert sqlite_rows(west) == [("WEST", hours), (None, hours)]
    none = emitted(tmp_path, "sqlite", body.format('"NORTH"'))
    assert sqlite_rows(none) == [(None, 0)]


ENUM = """\
enum Mood:
    sad
    ok

shape Note:
    id: Int
    mood: Mood | None
    text: Text
    weight: Float

source notes: Note = {target}.table("notes")

query q:
    from notes
    let one = 1
    group by {form}
    select {select}, n = count()
"""


def of_notes(directory: Path, target: str, form: str, select: str) -> str:
    result = cli.emit_sql(
        directory, ENUM.format(target=target, form=form, select=select), target
    )
    assert result.code == 0, result
    return " ".join(result.text.split())


def test_mysql_shows_a_key_as_its_group_by_has_it(tmp_path: Path) -> None:
    """Over JOIN rows ANY_VALUE beside WITH ROLLUP shows the row of a later group."""
    statement = of_notes(
        tmp_path, "mysql", "rollup(text, weight)", "text, weight, f = grouping(weight)"
    )
    assert "ANY_VALUE" not in statement
    assert "`text` COLLATE utf8mb4_0900_bin AS `text`, `weight` + 0 AS" in statement
    # A chain without the key of a flag adds the digit of the total.
    statement = of_notes(
        tmp_path,
        "mysql",
        "grouping sets((text, weight), (id), ())",
        "level = grouping_id(id, text, weight)",
    )
    assert "(GROUPING(`text` COLLATE utf8mb4_0900_bin) * 2 + " in statement


def test_mysql_rolls_no_enum_up(tmp_path: Path) -> None:
    """The GROUP BY has the key twice, of which WITH ROLLUP would make two totals."""
    statement = of_notes(tmp_path, "mysql", "rollup(mood)", "mood")
    assert "WITH ROLLUP" not in statement
    assert statement.count("UNION ALL") == 1


@pytest.mark.parametrize("form", ["rollup(mood)", "cube(mood, text)"])
def test_mysql_shows_an_enum_of_several_sets_under_one_collation(
    tmp_path: Path, form: str
) -> None:
    """A label that is computed from two columns can have two collations, for which MySQL finds no
    common column of the SELECTs (error 1271)."""
    statement = of_notes(tmp_path, "mysql", form, "mood")
    sets = 4 if "cube" in form else 2
    shown = "SELECT `mood` COLLATE utf8mb4_0900_bin AS `mood`"
    assert statement.count(shown) == sets // 2
    assert statement.count("SELECT NULL AS `mood`") == sets // 2


@pytest.mark.parametrize(
    ("key", "shown"),
    [
        ("any(z.qty == sales.qty for z in others)", r"MIN\(EXISTS \(SELECT 1 .*?\)\)"),
        (
            '("yes" if any(z.qty == sales.qty for z in others) else "no")',
            r"ANY_VALUE\(CASE WHEN EXISTS \(SELECT 1 .*? END\) COLLATE utf8mb4_0900_bin",
        ),
    ],
)
@pytest.mark.parametrize(
    ("form", "own", "rollups"),
    [
        ("rollup(k)", 1, 0),
        ("grouping sets((k), ())", 1, 0),
        # The sets without the key have their rollup still.
        ("cube(k, region)", 2, 1),
        ("grouping sets((k), (region, nation), (region))", 1, 1),
    ],
)
def test_mysql_rolls_no_key_with_an_any_up(
    tmp_path: Path, form: str, own: int, rollups: int, key: str, shown: str
) -> None:
    """GROUPING finds a key that holds a subquery in no GROUP BY (error 3602), and a SELECT that
    shows it without a function is refused (1055)."""
    body = (
        'source others: Sale = mysql.table("others")\n\n'
        f"query q:\n    from sales\n    let k = {key}\n    group by {form}\n"
        "    select k, off = grouping(k), n = count()\n"
    )
    statement = " ".join(emitted(tmp_path, "mysql", body).split())
    assert len(re.findall(f"SELECT {shown} AS `k`, FALSE", statement)) == own
    rolled = re.findall("GROUP BY ((?:(?!GROUP BY).)*) WITH ROLLUP", statement)
    assert len(rolled) == rollups
    assert not any("EXISTS" in keys for keys in rolled)
    assert not re.search(r"GROUPING\([^()]*EXISTS", statement)
    # The sets without the key have None there.
    assert "SELECT NULL AS `k`" in statement


ORDERS = {
    "mood": "    order by mood, text\n",
    "a window": "",
    "a query with qualify": "    qualify rank() window(partition by text order by n) <= 2\n    order by mood, text\n",
    "a later query": "\nquery later:\n    from q\n    select kind = mood, n\n    order by kind, n\n",
}


@pytest.mark.parametrize("order", ORDERS)
def test_mysql_sorts_an_enum_of_several_sets_by_its_declaration(
    tmp_path: Path, order: str
) -> None:
    """MySQL makes a VARCHAR of the ENUM of two SELECTs, which sorts by its letters."""
    window = ", place = rank() window(order by mood)" if order == "a window" else ""
    select = "mood, text" + window
    text = ENUM.format(target="mysql", form="rollup(mood, text)", select=select)
    result = cli.emit_sql(tmp_path, text + ORDERS[order], "mysql")
    assert result.code == 0, result
    place = (
        r"NULLIF\(FIELD\(CAST\(`\w+` AS CHAR CHARACTER SET utf8mb4\) "
        r"COLLATE utf8mb4_0900_bin, 'sad', 'ok'\), 0\) ASC"
    )
    assert re.search(place, " ".join(result.text.split()))


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_a_total_over_a_constant_key_is_none_too(tmp_path: Path, target: str) -> None:
    """A server that reads `1` as a constant shows it in the total over it."""
    statement = of_notes(tmp_path, target, "rollup(one)", "one, f = grouping(one)")
    assert statement.count("COALESCE(1, 1)") == 3


def test_postgres_computes_with_a_key_above_the_groups_of_several_sets(
    tmp_path: Path,
) -> None:
    """Beside the groups it can compute `key + 0` from an equal key or a constant, which has a value
    in the total over the key."""
    shape = ENUM.format(target="postgres", form="", select="").partition("query q")[0]
    text = f"""\
{shape}table t:
    from notes
    select low = weight, high = weight

query q:
    from t
    group by rollup(low, high)
    select low, high, n = count()
"""
    result = cli.emit_sql(tmp_path, text, "postgres")
    assert result.code == 0, result
    assert (
        'SELECT "low" + 0 AS "low", "high" + 0 AS "high", "n" AS "n" FROM ( '
        'SELECT "low" AS "low", "high" AS "high", COUNT(*) AS "n" FROM "t" '
        'GROUP BY ROLLUP ("low", "high") ) AS "__pietto_sets" )'
    ) in " ".join(result.text.split())
    body = """\
query q:
    from sales
    let share = {}
    group by rollup(region, share)
    select region, share, n = count(), least = min(share)
"""
    for value, above in (
        ("qty / 4.0", 'CAST("share" AS pg_catalog.numeric(32, 12))'),
        ("Float(2.5)", '"share" + 0'),
    ):
        computed = emitted(tmp_path, "postgres", body.format(value))
        shown, groups = " ".join(computed.split()).split(" FROM ( SELECT ")
        assert f'{above} AS "share", "n" AS "n", "least" AS "least"' in shown
        key = groups.split('ROLLUP ("region", ')[1].split(') ) AS "__pietto_sets"')[0]
        assert groups.startswith(f'"region" AS "region", {key} AS "share", COUNT(*)')


@pytest.mark.parametrize(
    ("form", "select"),
    [
        # Keys that are shown as they are.
        ("rollup(text, one)", "text, one, low = min(weight)"),
        # A column that no other key can be.
        ("rollup(text, weight)", "text, weight"),
        # One set.
        ("text, weight", "text, weight"),
    ],
)
def test_postgres_adds_the_zero_beside_the_groups_where_no_total_can_show_a_key(
    tmp_path: Path, form: str, select: str
) -> None:
    statement = of_notes(tmp_path, "postgres", form, select)
    assert "__pietto_sets" not in statement
    assert '"weight" + 0 AS' in statement or 'MIN("weight") + 0 AS' in statement


def test_mysql_gives_a_key_outside_a_chain_no_type(tmp_path: Path) -> None:
    """A column of a derived table that is NULL in each SELECT is a VARCHAR, and so would the key
    be in the rows of the other chains."""
    body = "query q:\n    from sales\n    group by grouping sets((region), (channel), ())\n    select region, channel, n = count()\n"
    statement = emitted(tmp_path, "mysql", body)
    assert "`__pietto_totals`.`region` AS `region`" in statement
    assert "`__pietto_totals`.`channel`" not in statement
    # In the rollup, in the row beside it, and not in the chain of the channel.
    assert statement.count("NULL AS `channel`") == 2


def test_mysql_keeps_two_keys_of_one_column_apart(tmp_path: Path) -> None:
    """Once it has merged `w`, MySQL takes both for one key, and calls the second no total."""
    body = """\
table w:
    from sales
    select one = channel, two = channel, more = qty + 1, other = qty, plain = region

query q:
    from w
    let again = other + 1
    group by rollup(one, two, more, again, plain)
    select one, two, more, again, off = grouping(two), n = count()
"""
    statement = " ".join(emitted(tmp_path, "mysql", body).split())
    assert "GROUP BY `one`, COALESCE(`two`, `two`), `more`, COALESCE(" in statement
    assert "GROUPING(COALESCE(`two`, `two`)) = 1" in statement or (
        "GROUPING(COALESCE(`two`, `two`)) AS" in statement
    )
    assert "COALESCE(`plain`" not in statement


@pytest.mark.parametrize(
    ("one", "other"),
    [
        ("qty < 2", "not (qty >= 2)"),
        ("qty < 2", "not (not (qty < 2))"),
        ("qty == 2", "qty in (2)"),
        ("qty != 2", "not (qty in (2))"),
        ("qty not in (1, 2)", "not (qty in (1, 2))"),
        ("channel is None", "not (channel is not None)"),
        ("not (channel is None)", "channel is not None"),
        ("1 <= qty <= 3", "not (not (1 <= qty <= 3))"),
        ("1 <= qty <= 1", "qty == 1"),
        ('nation like "A%"', 'not (nation not like "A%")'),
        ("same_value(qty, channel)", "not (not same_value(qty, channel))"),
        ("qty < 2 and ok", "not (qty >= 2 or not ok)"),
        ("qty < 2 and ok", "qty < 2 and not (not ok)"),
        ("qty < 2 or (ok or id > 1)", "(qty < 2 or ok) or id > 1"),
        ("not ok", "not (not (not ok))"),
        ("1 if qty < 2 else 0", "1 if not (qty >= 2) else 0"),
        ("qty * 2", "+(qty * 2)"),
    ],
)
@pytest.mark.parametrize("below", [False, True], ids=["written", "of a table"])
def test_mysql_keeps_two_forms_of_one_test_apart(
    tmp_path: Path, one: str, other: str, below: bool
) -> None:
    """Its parser makes one item of both. Under WITH ROLLUP they would be one key, with a value in
    the total over the second."""
    body = f"""\
table w:
    from sales
    select id, nation, channel, qty, ok{f", first = {one}" if below else ""}

query q:
    from w
{"" if below else f"    let first = {one}"}
    let second = {other}
    group by rollup(first, second)
    select first, second, off = grouping(second), n = count()
"""
    statement = emitted(tmp_path, "mysql", body)
    [clause] = re.findall(r"GROUP BY\n(.*?)\nWITH ROLLUP", statement, re.S)
    first, second = (key.strip() for key in clause.split(",\n"))
    assert first.startswith("COALESCE(") != second.startswith("COALESCE(")
    assert f"GROUPING({second}) AS" in statement


@pytest.mark.parametrize(
    ("one", "other", "coalesced"),
    [
        ("n == 3", "not (n != 3)", True),
        ("most > 1", "not (not (most > 1))", True),
        ("n == 3", "n == 2", False),
    ],
)
def test_mysql_keeps_two_forms_of_one_test_of_groups_apart(
    tmp_path: Path, one: str, other: str, coalesced: bool
) -> None:
    """A table can compute both from an aggregate of the table below, which MySQL stores."""
    body = f"""\
table totals:
    from sales
    group by region
    select region, n = count(), most = max(qty)

table w:
    from totals
    select first = {one}, second = {other}

query q:
    from w
    group by rollup(first, second)
    select first, second, off = grouping(second), n = count()
"""
    statement = emitted(tmp_path, "mysql", body)
    second = "COALESCE(`second`, `second`)" if coalesced else "`second`"
    assert f"GROUP BY\n    `first`,\n    {second}\nWITH ROLLUP" in statement
    assert f"GROUPING({second}) AS" in statement


@pytest.mark.parametrize(
    ("one", "other"),
    [
        # MySQL reads a Bool that is no test as `ok <> 0` behind two NOTs, and `NOT ok` as `ok = 0`.
        ("ok", "not (not ok)"),
        ("ok", "ok == True"),
        ("not ok", "ok == False"),
        ("1 if ok else 0", "1 if not (not ok) else 0"),
        # It neither turns a comparison around nor sorts a list.
        ("qty < 2", "2 > qty"),
        ("qty in (1, 2)", "qty in (2, 1)"),
        ("qty < 2 and ok", "ok and qty < 2"),
        ("qty < 2", "not (qty < 2)"),
        ("not (1 <= qty <= 1)", "qty != 1"),
        # Nor does it calculate.
        ("qty", "-(-qty)"),
        ("qty", "qty + 0"),
        ("qty * 2", "2 * qty"),
    ],
)
def test_mysql_leaves_two_keys_that_its_parser_tells_apart(
    tmp_path: Path, one: str, other: str
) -> None:
    body = f"""\
query q:
    from sales
    let first = {one}
    let second = {other}
    group by rollup(first, second)
    select first, second, off = grouping(second), n = count()
"""
    assert "COALESCE(" not in emitted(tmp_path, "mysql", body).split("LEFT JOIN")[1]


@pytest.mark.parametrize("join", ["inner", "left"])
@pytest.mark.parametrize(
    ("share", "value"),
    [("Float(id)", "round({}share)"), ("Decimal(id, 5, 2)", "round({}share, 1)")],
)
def test_mysql_keeps_a_value_of_a_table_apart_from_the_same_one_over_its_columns(
    tmp_path: Path, join: str, share: str, value: str
) -> None:
    """MySQL merges `v` and has one item for both. Behind the LEFT JOIN the second can be None."""
    body = f"""\
table w:
    from sales
    select id, share = {share}

table v:
    from w
    select id, share, mine = {value.format("")}

query q:
    from sales
    {join} join v on v.id == sales.qty
    let again = {value.format("v.")}
    group by rollup(v.mine, again)
    select v.mine, again, off = grouping(again), n = count()
"""
    statement = emitted(tmp_path, "mysql", body)
    [clause] = re.findall(r"GROUP BY\n(.*?)\nWITH ROLLUP", statement, re.S)
    first, second = (key.strip() for key in clause.split(",\n"))
    assert "`.`mine`" in first and not first.startswith("COALESCE(")
    assert second.startswith("COALESCE(")


CONSTANTS = """\
table tagged:
    from sales
    select id, region, qty, level = 1, zero = 0, tax = 0.0, tag = concat("a", "b"), flag = True, at = now(), seen = now(), label = concat(region, "!")

table passed:
    from tagged
    select id, region, level

table stored:
    from tagged
    select id, region, level
    order by id
    limit 5

query q:
    from {source}
    group by {form}
    select n = count(), off = grouping({key})
"""
REGION = "`region` COLLATE utf8mb4_0900_bin"
JOINED = "sales\n    left join tagged on tagged.id == sales.qty"
BOTH = "    let both = concat(tagged.tag, sales.region)"


@pytest.mark.parametrize(
    ("source", "form", "key", "written"),
    [
        (
            "tagged",
            "rollup(region, level)",
            "level",
            [REGION, "COALESCE(`level`, `level`)"],
        ),
        ("passed", "rollup(level)", "level", ["COALESCE(`level`, `level`)"]),
        # An average of a Decimal adds 0.0.
        (
            "tagged",
            "rollup(region, tax)",
            "tax",
            [REGION, "COALESCE(`tax`, `tax`)"],
        ),
        # Also where the JOIN leaves the constant out.
        (
            JOINED,
            "rollup(tagged.tag)",
            "tagged.tag",
            [
                "COALESCE(`tagged`.`tag`, `tagged`.`tag`) COLLATE utf8mb4_0900_bin",
            ],
        ),
        # A HAVING tells the sets of `region, rollup(both)` apart. It reads no value that MySQL
        # computes while it plans, behind an outer JOIN: not one of constants,
        (
            f"{JOINED}\n    inner join stored on stored.id == tagged.qty\n{BOTH}",
            "sales.region, rollup(both)",
            "both",
            [
                "`sales`.`region` COLLATE utf8mb4_0900_bin",
                "CONCAT(COALESCE(`tagged`.`tag`, `tagged`.`tag`), `sales`.`region`)"
                " COLLATE utf8mb4_0900_bin",
            ],
        ),
        (
            f"{JOINED}\n    inner join stored on stored.id == tagged.qty\n{BOTH}",
            "rollup(both)",
            "both",
            ["CONCAT(`tagged`.`tag`, `sales`.`region`) COLLATE utf8mb4_0900_bin"],
        ),
        # nor one of the row that the WHERE names.
        (
            f"{JOINED}\n    where tagged.id == 3",
            "sales.region, rollup(tagged.label)",
            "tagged.label",
            [
                "`sales`.`region` COLLATE utf8mb4_0900_bin",
                "COALESCE(`tagged`.`label`, `tagged`.`label`) COLLATE utf8mb4_0900_bin",
            ],
        ),
        (
            f"{JOINED}\n    where tagged.id > 3",
            "sales.region, rollup(tagged.label)",
            "tagged.label",
            [
                "`sales`.`region` COLLATE utf8mb4_0900_bin",
                "`tagged`.`label` COLLATE utf8mb4_0900_bin",
            ],
        ),
        (
            "tagged\n    let next = level + 1",
            "rollup(level, zero, next)",
            "zero",
            [
                "COALESCE(`level`, `level`)",
                "COALESCE(`zero`, `zero`)",
                "`level` + 1",
            ],
        ),
        # A COALESCE of a time has a value also for a row that a JOIN leaves out.
        ("tagged", "rollup(flag, at)", "at", ["`flag`", "`at`"]),
        (
            JOINED,
            "rollup(tagged.at, tagged.seen)",
            "tagged.seen",
            [
                "`tagged`.`at`",
                "CAST(CAST(NULLIF(`tagged`.`seen`, NULL) AS CHAR) AS DATETIME(6))",
            ],
        ),
        # No SELECT has a total over the key.
        (
            "tagged",
            "grouping sets((level), (region))",
            "level",
            ["`level`", REGION],
        ),
        # MySQL stores the rows of a LIMIT, and a stored column is no constant.
        ("stored", "rollup(region, level)", "level", [REGION, "`level`"]),
        ("tagged", "rollup(region, qty)", "qty", [REGION, "`qty`"]),
    ],
)
def test_mysql_has_a_constant_that_a_table_fills_in_for_no_key(
    tmp_path: Path, source: str, form: str, key: str, written: list[str]
) -> None:
    """MySQL merges `tagged` and has 1 for `level`: each 1 of the SELECT, as that of a flag, was
    NULL in a total over it. A COLLATE of the text that it computes ended the server behind a LEFT
    JOIN."""
    body = CONSTANTS.format(source=source, form=form, key=key)
    clauses = re.findall(
        r"GROUP BY\n((?:    .*\n?)+)", emitted(tmp_path, "mysql", body)
    )
    keys = [item.strip().rstrip(",") for text in clauses for item in text.splitlines()]
    assert keys == written


@pytest.mark.parametrize("join", ["inner", "left"])
@pytest.mark.parametrize(
    ("value", "written"),
    [
        ("w.id * 2", "COALESCE((`w`.`id` * 2), (`w`.`id` * 2))"),
        ("w.id * 3", "`w`.`id` * 3"),
    ],
)
def test_mysql_keeps_a_value_written_again_apart_from_the_key_that_a_table_computes(
    tmp_path: Path, join: str, value: str, written: str
) -> None:
    """MySQL knows both as one value, also behind a LEFT JOIN, where `w.id` can be None."""
    body = f"""\
table w:
    from sales
    select id, twice = id * 2

query q:
    from sales
    {join} join w on w.id == sales.qty
    let again = {value}
    group by rollup(w.twice, again)
    select twice = w.twice, again, off = grouping(again), n = count()
"""
    statement = " ".join(emitted(tmp_path, "mysql", body).split())
    statement = re.sub(r"`__pietto_input1_\w+`", "`w`", statement)
    assert f"GROUP BY `w`.`twice`, {written} WITH ROLLUP" in statement


@pytest.mark.parametrize(
    ("lets", "where", "keys"),
    [
        ("", "", "one, two, three"),
        # An index may answer a column of the GROUP BY, so the first one is a COALESCE already.
        ("", "    where qty > 2\n", "one, two, three"),
        ("", "    where qty > 2\n", "three, region, one, two"),
        ("    let own = coalesce(one, one)\n", "", "one, own, two"),
        ("    let own = coalesce(one, one)\n", "    where qty > 2\n", "own, two, one"),
        ("", "", ", ".join(f"n{at}" for at in range(40))),
    ],
)
def test_mysql_has_no_key_of_one_column_twice(
    tmp_path: Path, lets: str, where: str, keys: str
) -> None:
    names = ["one", "two", "three", *(f"n{at}" for at in range(40))]
    body = f"""\
table w:
    from sales
    select {", ".join(f"{name} = channel" for name in names)}, qty, region

query q:
    from w
{lets}{where}    group by rollup({keys})
    select {keys}, n = count()
"""
    statement = emitted(tmp_path, "mysql", body)
    assert len(statement) < 100_000
    clause = statement.split("GROUP BY\n")[1].split("\nWITH ROLLUP")[0]
    # As the server reads them once it has merged `w`.
    items = re.sub(r"`(?:one|two|three|n\d+)`", "`channel`", clause).split(",\n")
    assert len(items) == keys.count(",") + 1
    assert len(set(items)) == len(items)


@pytest.mark.parametrize(
    ("below", "keys", "select", "written"),
    [
        # MySQL knows `heavy.weight` as `notes.weight`, the direct key, once it has merged `heavy`.
        (
            "notes.id, notes.weight",
            "notes.weight, heavy.weight",
            "w = heavy.weight, f = grouping(notes.weight)",
            "`notes`.`weight` + 0, COALESCE(`heavy`.`weight`, `heavy`.`weight`) + 0",
        ),
        (
            "notes.id, notes.weight",
            "heavy.weight, notes.weight",
            "v = notes.weight, w = heavy.weight",
            "COALESCE(`heavy`.`weight`, `heavy`.`weight`) + 0, `notes`.`weight` + 0",
        ),
        # The direct input has another alias already, as an output has the name of its column.
        (
            "notes.id, notes.weight",
            "notes.weight, heavy.weight",
            "weight = heavy.weight",
            "`__pietto_input`.`weight` + 0, `heavy`.`weight` + 0",
        ),
        # The two have different names there.
        (
            "notes.id, grams = notes.weight",
            "notes.weight, heavy.grams",
            "w = heavy.grams",
            "`notes`.`weight` + 0, `heavy`.`grams` + 0",
        ),
        # A key that is a column is no computed one.
        (
            "notes.id, notes.text",
            "notes.id, heavy.id",
            "w = heavy.id",
            "`notes`.`id`, `heavy`.`id`",
        ),
    ],
)
def test_mysql_tells_a_key_of_a_merged_table_from_the_direct_one(
    tmp_path: Path, below: str, keys: str, select: str, written: str
) -> None:
    head = ENUM.split("query q:")[0].format(target="mysql")
    body = f"""\
{head}table heavy:
    from notes
    select {below}

query q:
    from notes
    inner join heavy on heavy.id == notes.id
    group by rollup({keys})
    select {select}, n = count()
"""
    result = cli.emit_sql(tmp_path, body, "mysql")
    assert result.code == 0, result
    text = " ".join(result.text.rsplit("-- q", 1)[1].split())
    text = re.sub(r"`__pietto_input1_\w+`", "`__pietto_input`", text)
    assert f"GROUP BY {written} WITH ROLLUP" in text


def test_mysql_tells_the_keys_of_two_sources_apart_that_can_be_views(
    tmp_path: Path,
) -> None:
    head = ENUM.split("query q:")[0].format(target="mysql")
    body = f"""\
{head}source archive: Note = mysql.table("archive")

query q:
    from notes
    inner join archive on archive.id == notes.id
    group by rollup(notes.weight, archive.weight)
    select v = notes.weight, w = archive.weight, n = count()
"""
    result = cli.emit_sql(tmp_path, body, "mysql")
    assert result.code == 0, result
    text = " ".join(result.text.split())
    keys = "COALESCE(`notes`.`weight`, `notes`.`weight`) + 0, `archive`.`weight` + 0"
    assert f"GROUP BY {keys} WITH ROLLUP" in text


UNTOLD = """\
table told:
    from sales
    select id, region, qty, channel, unknown = channel is None, absent = not (channel is not None)

query q:
    from told
    inner join sales on sales.id == told.qty
    let gone = told.channel is None
    let lost = sales.channel is None
    let kind = 1 if lost else 2
    let known = sales.channel is not None
    let present = not told.absent
    let fee = 1.5 if lost else 0.0
    group by {form}
    select {select}, n = count()
"""


@pytest.mark.parametrize(
    ("form", "select", "key"),
    [
        ("rollup(lost)", "f = grouping(lost)", "(`sales`.`channel` <=> NULL)"),
        ("rollup(lost)", "lost, f = grouping(lost)", "(`sales`.`channel` <=> NULL)"),
        (
            "rollup(told.unknown)",
            "f = grouping(told.unknown)",
            "    (`channel` <=> NULL) AS `unknown`",
        ),
        # MySQL has `absent` as `channel IS NULL` before it reads the NOT around it.
        (
            "rollup(present)",
            "f = grouping(present)",
            "    NOT (NOT (`channel` <=> NULL)) AS `absent`",
        ),
        (
            "cube(kind, told.region)",
            "told.region, f = grouping_id(kind, told.region)",
            "CASE WHEN (`sales`.`channel` <=> NULL) THEN 1 ELSE 2 END",
        ),
        (
            "rollup(fee)",
            "fee, f = grouping(fee)",
            "CASE WHEN (`sales`.`channel` <=> NULL) THEN 1.5 ELSE 0.0 END",
        ),
        # A GROUPING of the SQL numbers these sets.
        (
            "grouping sets((lost, told.region), ())",
            "lost",
            "(`sales`.`channel` <=> NULL)",
        ),
        # No GROUPING names the key, or MySQL knows no constant in it.
        ("rollup(lost)", "lost, s = sum(told.qty)", None),
        ("rollup(known)", "f = grouping(known)", None),
        # The flag of a key that no `WITH ROLLUP` has is a constant in each SELECT.
        ("grouping sets((lost, told.region), (known))", "f = grouping(lost)", None),
        (
            "grouping sets((told.region, told.qty), (told.region), (lost))",
            "f = grouping(lost)",
            None,
        ),
    ],
)
def test_mysql_computes_a_null_test_that_a_flag_names_for_each_row(
    tmp_path: Path, form: str, select: str, key: str | None
) -> None:
    """MySQL knows the null test of a column that is NOT NULL as a constant. A GROUPING of it over
    the rows of a JOIN ended the server, unless the SELECT has the key, and a test of the key by a
    column of another table was left out."""
    body = UNTOLD.format(form=form, select=select)
    statement = emitted(tmp_path, "mysql", body)
    assert ("<=> NULL)" in statement) == (key is not None), statement
    assert key is None or key in statement, statement


@pytest.mark.parametrize(
    ("form", "flag"),
    [
        ("rollup(lost, gone)", "grouping(gone)"),
        ("cube(gone, lost)", "grouping(lost)"),
        ("rollup(gone, lost)", "grouping_id(gone, lost)"),
        ("rollup(lost, told.unknown)", "grouping(told.unknown)"),
        ("rollup(gone, told.unknown)", "grouping(gone)"),
        ("rollup(told.unknown, gone, lost)", "grouping_id(gone, lost, told.unknown)"),
    ],
)
def test_mysql_has_no_other_key_with_the_text_of_one_that_a_flag_names(
    tmp_path: Path, form: str, flag: str
) -> None:
    """MySQL merges `told`, and then `gone` and `unknown` are one test of one column."""
    body = UNTOLD.format(form=form, select=f"f = {flag}")
    statement = emitted(tmp_path, "mysql", body)
    unknown = re.search(r"^    (.*) AS `unknown`", statement, re.M)
    assert unknown is not None
    test = unknown[1].replace("`channel`", "`told`.`channel`")
    merged = re.sub(r"[()]", "", statement.replace("`told`.`unknown`", test))
    rollups = re.findall(r"\nGROUP BY\n(.*?)\nWITH ROLLUP", merged, re.S)
    assert rollups
    for rollup in rollups:
        keys = rollup.split(",\n")
        assert len(set(keys)) == len(keys), rollup


EXTREMES = "most = max(qty), least = min(qty), sorts = count_distinct(qty)"


@pytest.mark.parametrize(
    "where",
    [
        "channel == qty",
        "channel > qty",
        "channel == qty + 1",
        "any(o.id == sales.id for o in sales)",
    ],
)
def test_mysql_keeps_the_key_in_a_flag_beside_extremes_alone(
    tmp_path: Path, where: str
) -> None:
    """There MySQL may read the wrong keys of an index, so MIN and MAX read a COALESCE, but no flag
    does: GROUPING takes what the GROUP BY has."""
    group = "    group by rollup(region, channel)\n"
    select = (
        "    select region, channel, off = grouping(region), "
        f"level = grouping_id(region, channel), {EXTREMES}\n"
    )
    for body in [
        f"query q:\n    from sales\n    where {where}\n{group}{select}",
        f"table few:\n    from sales\n    where {where}\n    select region, channel, qty\n\n"
        f"query q:\n    from few\n{group}{select}",
    ]:
        statement = " ".join(emitted(tmp_path, "mysql", body).split())
        [keys] = re.findall(r"GROUP BY (.*?) WITH ROLLUP", statement)
        assert f"GROUPING({keys}) AS" in statement
        assert f"GROUPING({keys.split(', ')[0]}) AS" in statement
        if where == "channel == qty":
            assert "MAX(COALESCE(`qty`))" in statement


@pytest.mark.parametrize(
    ("form", "test", "coalesced"),
    [
        # Each set of the second form that is no beginning of the first has a SELECT of its own.
        ("grouping sets((channel), (region))", 'nation == "ALPHA"', True),
        ("grouping sets((region, channel), (ok))", 'nation == "ALPHA"', True),
        # Under WITH ROLLUP MySQL reads the rows, and beside a key with a COLLATE.
        ("rollup(channel)", 'nation == "ALPHA"', False),
        ("rollup(channel, region)", 'nation == "ALPHA"', False),
        ("grouping sets((region), (nation))", 'nation == "ALPHA"', False),
        ("grouping sets((channel), (region))", 'nation != "ALPHA"', False),
    ],
)
def test_mysql_reads_the_extremes_of_a_set_alone_from_the_rows(
    tmp_path: Path, form: str, test: str, coalesced: bool
) -> None:
    """MySQL finds the keys of a text by the collation of the column, and takes the MAX of a group
    from a key of `alpha`."""
    body = f"query q:\n    from sales\n    where {test}\n    group by {form}\n    select most = max(qty)\n"
    statement = emitted(tmp_path, "mysql", body)
    assert ("MAX(COALESCE(`qty`))" in statement) == coalesced
    assert ("MAX(`qty`)" in statement) != coalesced


@pytest.mark.parametrize(
    ("form", "test", "coalesced"),
    [
        ("rollup(mood)", 'text == "a"', True),
        ("rollup(mood)", "0 <= id <= 4.5", True),
        ("grouping sets((mood), (id))", 'text == "a"', True),
        ("rollup(mood)", 'text != "a"', False),
        ("rollup(mood)", "id <= 4", False),
        ("grouping sets((mood), (mood, text))", 'text == "a"', False),
    ],
)
def test_mysql_reads_the_extremes_beside_the_key_of_an_enum_from_the_rows(
    tmp_path: Path, form: str, test: str, coalesced: bool
) -> None:
    """The total over an enum is a SELECT without a GROUP BY, whose MAX MySQL looks up in an index
    and tests by no condition."""
    body = ENUM.format(target="mysql", form=form, select="high = max(id)")
    body = body.replace("    group by", f"    where {test}\n    group by")
    body = body.replace(", n = count()", "")
    result = cli.emit_sql(tmp_path, body, "mysql")
    assert result.code == 0, result
    assert ("MAX(COALESCE(`id`))" in result.text) == coalesced


def test_mysql_keeps_the_flags_of_a_set_alone_beside_extremes(tmp_path: Path) -> None:
    """No `WITH ROLLUP` gives these two sets, and each flag is a constant of its SELECT."""
    body = f"""\
query q:
    from sales
    where channel == qty
    group by grouping sets((region, ok), (channel, region))
    select region, off = grouping(channel), level = grouping_id(channel, ok), {EXTREMES}
"""
    statement = emitted(tmp_path, "mysql", body)
    assert re.findall(r"(\w+) AS `off`,\n +(\w+) AS `level`", statement) == [
        ("TRUE", "2"),
        ("FALSE", "1"),
    ]


@pytest.mark.parametrize(
    "form", ["rollup(region)", "grouping sets((region), (channel))"]
)
def test_mysql_marks_the_rows_of_each_set(tmp_path: Path, form: str) -> None:
    """A reader computes a quotient of the groups only for a row that is there, which a column 1 of
    theirs says. No set lacks it, and the total of no row has it too."""
    body = f"""\
table few:
    from sales
    where qty > 0
    group by {form}
    select region, n = count(), mean = sum(qty) / count()

query q:
    from sales
    inner join few on few.mean == sales.qty and few.n == sales.id
    select sales.id, few.mean
"""
    statement = emitted(tmp_path, "mysql", body)
    marks = re.findall(r"(\S+|COALESCE\(\S+ 1\)) AS `__pietto_kept`", statement)
    assert marks and set(marks) <= {
        "1",
        "COALESCE(`__pietto_totals`.`__pietto_kept`, 1)",
    }


def test_mysql_compares_long_keys_by_a_part_of_them(tmp_path: Path) -> None:
    """Each use of `c` in a key stands for 6,000 columns: written out, the keys have 40 million, and
    take minutes and gigabytes."""
    long = ", ".join(["channel"] * 6000)
    lets = "".join(
        f"    let k{at} = coalesce({', '.join(['c'] * (400 + at))})\n"
        for at in range(16)
    )
    keys = ", ".join(f"k{at}" for at in range(16))
    body = (
        f"table wide:\n    from sales\n    select c = coalesce({long})\n\n"
        f"query q:\n    from wide\n{lets}    group by rollup({keys})\n    select n = count()\n"
    )
    began = time.process_time()
    assert "WITH ROLLUP" in emitted(tmp_path, "mysql", body)
    assert time.process_time() - began < 40


def test_postgres_flags_read_the_guarded_key_of_a_join(tmp_path: Path) -> None:
    body = """\
query q:
    from sales
    let t = sales
    inner join t on sales.id == t.channel
    let k = t.id + 1
    where sales.qty < 11 and k == 3
    group by rollup(k, sales.region)
    select k, g = grouping(k), level = grouping_id(sales.region, k), n = count(), high = max(k)
    having grouping(k) or count() > 0
"""
    statement = emitted(tmp_path, "postgres", body)
    value = '(CAST("t"."id" AS bigint) + 1)'
    key = f'CASE WHEN ("sales"."qty" < 11) THEN {value} ELSE NULL END'
    assert f'ROLLUP ({key}, "sales"."region")' in statement
    assert f"GROUPING({key})" in statement
    assert f'GROUPING("sales"."region", {key})' in statement
    # MAX reads the rows that passed the filter.
    assert f"MAX({value})" in statement


def test_mysql_writes_a_key_in_a_flag_as_its_group_by_does(tmp_path: Path) -> None:
    """MySQL refuses a GROUPING of another text. In a statement with `"K"` and `"k"` a text is written
    by where it stands, and in a flag of several keys it stands beside none of them."""
    body = """\
query q:
    from sales
    let label = Text(channel)
    let mark = "none"
    where region != "K" or region != "k"
    group by rollup(region, label, mark)
    select region, label, mark, level = grouping_id(region, label, mark), n = count()
"""
    statement = " ".join(emitted(tmp_path, "mysql", body).split())
    label, mark = "CONCAT(`channel`)", '\'["none", '
    assert mark in statement and "COALESCE('none'" not in statement
    assert statement.count(label) == statement.count(f"JSON_QUOTE({label})") > 2


@pytest.mark.parametrize("key", ["other.qty", "+other.qty"])
def test_mysql_hides_a_key_from_an_index_in_its_outputs_too(
    tmp_path: Path, key: str
) -> None:
    """The GROUP BY has a COALESCE of the key, as MySQL would read the hash index of `few` in order."""
    body = f"""\
table few:
    from sales
    select id, qty, channel
    order by id
    limit 5

query q:
    let other = few
    from few
    inner join other on other.qty == few.id
    let k = {key}
    where few.channel == 1
    group by rollup(k)
    select k, off = grouping(k), n = count()
"""
    statement = " ".join(emitted(tmp_path, "mysql", body).split())
    hidden = "COALESCE(`other`.`qty`, `other`.`qty`)"
    assert f"SELECT {hidden} AS `k`, GROUPING({hidden}) AS `off`," in statement
    assert f"GROUP BY {hidden} WITH ROLLUP" in statement


def test_mysql_numbers_its_own_column_beside_one_of_that_name(tmp_path: Path) -> None:
    body = """\
query q:
    from sales
    group by grouping sets((region, channel), (region))
    select __pietto_SET = count(), region, channel
"""
    statement = emitted(tmp_path, "mysql", body)
    assert "`__pietto_set_2` IN (0, 1)" in statement
    assert "`__pietto_set`" not in statement


JOINED = "    let o = sales\n    inner join o on o.id == sales.id\n"


@pytest.mark.parametrize(
    ("reader", "expected", "empty"),
    [
        (
            "select region, all_regions",
            [("EAST", 0), ("WEST", 0), (None, 1)],
            [(None, 1)],
        ),
        ("select n = count()", [(3,)], [(1,)]),
        ("select k = 1", [(1,), (1,), (1,)], [(1,)]),
        ("where all_regions\n    select region", [(None,)], [(None,)]),
    ],
)
@pytest.mark.parametrize("rows", ["", "    where qty > 0\n", JOINED])
@pytest.mark.parametrize("total_first", [True, False])
def test_a_reader_of_no_aggregate_has_each_total_once(
    tmp_path: Path,
    reader: str,
    expected: list[Row],
    empty: list[Row],
    rows: str,
    total_first: bool,
) -> None:
    """SQLite computes only what something reads, and an aggregate makes the SELECT of the set `()`
    one row."""
    keys = "region = sales.region, all_regions = grouping(sales.region)"
    total = "total = sum(sales.qty)"
    select = f"{total}, {keys}" if total_first else f"{keys}, {total}"
    body = (
        f"table report:\n    from sales\n{rows}    group by rollup(sales.region)\n"
        f"    select {select}\n\nquery q:\n    from report\n    {reader}\n"
    )
    statement = emitted(tmp_path, "sqlite", body)
    assert sorted(sqlite_rows(statement), key=repr) == sorted(expected, key=repr)
    assert sqlite_rows(statement, []) == empty


@pytest.mark.parametrize("reader", ["select n = count()", "select k = 1"])
def test_a_reader_of_no_column_has_the_rows_of_each_set(
    tmp_path: Path, reader: str
) -> None:
    """No set is `()`, and nothing reads a key or an aggregate of the groups."""
    body = (
        "table report:\n    from sales\n    where qty > 0\n"
        "    group by grouping sets((region), (nation))\n"
        "    select region, nation, off = grouping(nation), n = count()\n\n"
        f"query q:\n    from report\n    {reader}\n"
    )
    kept = [row for row in ROWS if row[4] is not None and row[4] > 0]
    groups = len({row[1] for row in kept}) + len({row[2] for row in kept})
    found = sqlite_rows(emitted(tmp_path, "sqlite", body))
    assert found == ([(groups,)] if "count" in reader else [(1,)] * groups)


@pytest.mark.parametrize(
    ("rows", "count"),
    [("    let k = 1\n    where qty > 0\n", 5), (JOINED + "    let k = 1\n", 6)],
)
def test_a_constant_key_reads_no_column_of_the_rows(
    tmp_path: Path, rows: str, count: int
) -> None:
    body = (
        f"query q:\n    from sales\n{rows}    group by rollup(k)\n"
        "    select k, f = grouping(k), n = count()\n"
    )
    statement = emitted(tmp_path, "sqlite", body)
    assert sorted(sqlite_rows(statement), key=repr) == [(1, 0, count), (None, 1, count)]
    assert sqlite_rows(statement, []) == [(None, 1, 0)]


def test_a_sum_is_zero_whatever_stands_for_its_none(tmp_path: Path) -> None:
    """It has a value everywhere, in a window as well, so that `coalesce` replaces nothing."""
    body = """\
query q:
    from sales
    where qty is None
    group by rollup(region)
    select:
        region
        five = coalesce(sum(qty), 5)
        less = coalesce(sum(qty), -5)
        zero = coalesce(sum(qty), 0)
        told = sum(qty) if count(qty) > 0 else None
        over = sum(max(qty)) window(partition by grouping(region))
        near = coalesce(sum(max(qty)) window(partition by grouping(region)), 7)
        most = coalesce(max(qty), 5)
"""
    statement = emitted(tmp_path, "sqlite", body)
    shown = (0, 0, 0, None, 0, 0, 5)
    assert sqlite_rows(statement) == [("WEST", *shown), (None, *shown)]
    assert sqlite_rows(statement, []) == [(None, *shown)]
    # The query of the groups gives the 0, once for each sum.
    postgres = emitted(tmp_path, "postgres", body)
    shown = re.findall(r'COALESCE\("sum_qty", \(?(-?\d+)', postgres)
    assert shown == ["5", "-5", "0"]
    assert postgres.count("SUM(") == postgres.count("COALESCE(CAST(SUM(") == 2


def test_a_sum_before_another_value_of_a_coalesce_is_zero(tmp_path: Path) -> None:
    """Only the value before a last 0 has its None replaced by that 0."""
    body = """\
query q:
    from sales
    where qty is None
    group by rollup(region)
    select:
        region
        one = sum(qty)
        two = coalesce(sum(qty), sum(id), 0)
        three = coalesce(sum(qty), max(id), 0)
        last = coalesce(max(qty), sum(qty), 0)
        over = coalesce(sum(max(qty)) window(partition by grouping(region)), sum(id), 0)
"""
    statement = emitted(tmp_path, "sqlite", body)
    shown = (0, 0, 0, 0, 0)
    assert sqlite_rows(statement) == [("WEST", *shown), (None, *shown)]
    assert sqlite_rows(statement, []) == [(None, *shown)]


@pytest.mark.parametrize("target", ["postgres", "mysql", "sqlite"])
@pytest.mark.parametrize("form", ["rollup(a)", "cube(a, b)", "a, rollup(b)"])
@pytest.mark.parametrize("between", [False, True])
def test_subtotals_need_the_fields_of_their_source(
    tmp_path: Path, target: str, form: str, between: bool
) -> None:
    """A source without a shape says none, and no text can name the keys."""
    table = "table t:\n    from s\n    select a, b\n\n" if between else ""
    read = "t" if between else "s"
    text = (
        f'source s = {target}.table("s")\n\n{table}query q:\n    from {read}\n'
        f"    group by {form}\n    select a, n = count()\n"
    )
    assert cli.check(tmp_path, text).code == 0
    explained = cli.run("explain", tmp_path / "main.pietto")
    for result in [cli.emit_sql(tmp_path, text, target), explained]:
        assert result.code == 1
        assert (
            f"SQL of subtotals over {read}, whose fields are not known, is not available"
            in result.err.decode()
        )


def test_the_speed_rewrite_moves_no_test_below_a_total(tmp_path: Path) -> None:
    """A reader that keeps some regions reads totals over all of them as well."""
    body = """\
table by_region:
    from sales
    group by {}
    select region, all_regions = grouping(region), total = sum(qty)

query q:
    from sales
    let t = by_region
    inner join t on t.region == sales.region
    where sales.id == 1
    select t.region, t.total
"""
    several = emitted(tmp_path, "postgres", body.format("rollup(region)"))
    inside = several[: several.index("GROUP BY")]
    assert "WHERE" not in inside and "EXISTS" not in inside


def test_the_json_names_the_sets_and_the_flags_of_a_query(tmp_path: Path) -> None:
    body = """\
query q:
    from sales
    group by region, rollup(nation, channel)
    select:
        area = region
        nation
        no_nation = grouping(nation)
        level = grouping_id(region, nation, channel)
        label = "All" if grouping(nation) else coalesce(nation, "none")
        n = count()
        share = rank() window(order by count() desc)

query reader:
    from q
    where not no_nation
    select area, n
"""
    result = cli.emit_sql(
        tmp_path, SHAPE.format(target="postgres") + body, "postgres", "--format=json"
    )
    assert result.code == 0, result
    query, reader = result.json["artifacts"]
    assert query["grouping_sets"] == {
        "keys": ["region", "nation", "channel"],
        "sets": [["region", "nation", "channel"], ["region", "nation"], ["region"]],
        "outputs": [
            {"output": "area", "function": None, "keys": ["region"]},
            {"output": "nation", "function": None, "keys": ["nation"]},
            {"output": "no_nation", "function": "grouping", "keys": ["nation"]},
            {
                "output": "level",
                "function": "grouping_id",
                "keys": ["region", "nation", "channel"],
            },
        ],
    }
    assert set(reader) == {"kind", "name", "sql"}


def test_the_json_knows_a_key_by_each_of_its_names(tmp_path: Path) -> None:
    body = """\
query q:
    from sales
    let area = region
    let small = qty < 5
    group by rollup(area, nation, small)
    select land = region, sales.nation, small, n = count()
"""
    result = cli.emit_sql(
        tmp_path, SHAPE.format(target="sqlite") + body, "sqlite", "--format=json"
    )
    (query,) = result.json["artifacts"]
    assert query["grouping_sets"]["keys"] == ["area", "nation", "small"]
    assert query["grouping_sets"]["outputs"] == [
        {"output": name, "function": None, "keys": [key]}
        for name, key in [("land", "area"), ("nation", "nation"), ("small", "small")]
    ]


def test_one_set_is_no_member_of_the_json(tmp_path: Path) -> None:
    """`grouping sets((region))` is an ordinary GROUP BY."""
    body = "query q:\n    from sales\n    group by grouping sets((region))\n    select region, n = count()\n"
    result = cli.emit_sql(
        tmp_path, SHAPE.format(target="sqlite") + body, "sqlite", "--format=json"
    )
    assert [set(item) for item in result.json["artifacts"]] == [{"kind", "name", "sql"}]

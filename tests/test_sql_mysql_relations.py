from __future__ import annotations

import re
from itertools import pairwise
from pathlib import Path

from _pietto_sql_mysql_case import mysql_lower
import _pietto_cli_public as cli_public
import pytest
from _pietto_sql_emission_pushed import misread_equalities

SOURCE = (
    "shape User:\n"
    "    email: Text | None\n"
    "    age: Int\n"
    "    deleted_at: Timestamp | None\n"
    'source users: User = mysql.table("app.users")\n'
    'cut: Timestamp = "2020-03-01 10:00:00"\n'
)


def test_matches_relation_uses_case_sensitive_native_regexp(tmp_path: Path) -> None:
    run = cli_public.emit_sql(
        tmp_path,
        SOURCE + "table matching:\n"
        "    from users\n"
        '    where matches(email, "@")\n'
        "    select:\n"
        "        email\n",
        "mysql",
        "--format",
        "json",
    )

    assert run.code == 0, run.json
    assert run.json["diagnostics"] == []
    (artifact,) = run.json["artifacts"]
    assert "WHERE REGEXP_LIKE(`email`, '@', 'c')" in artifact["sql"]


READINGS = (
    "shape Reading:\n    id: Int\n    x: Float\n    y: Float\n    k: Text\n"
    'source readings: Reading = mysql.table("app.readings")\n'
    "query result:\n    from readings\n"
)


@pytest.mark.parametrize(
    ("body", "written"),
    [
        pytest.param(
            "    group by x, k\n    select k, shown = x, n = count()\n"
            "    having shown > 0.5\n    order by shown desc, k\n",
            [
                "ANY_VALUE(`x`) AS `shown`",
                "GROUP BY\n    `x` + 0e0,\n    `k`\n",
                "HAVING\n    MIN(`x`) > 0.5\n",
                "ORDER BY\n    ANY_VALUE(`x`) DESC,\n    `k` ASC",
            ],
            id="group by",
        ),
        pytest.param(
            "    let by_x = window(partition by x order by k)\n    group by x, k\n"
            "    select:\n        x\n        k\n        r = row_number() window by_x\n"
            "        p = lag(x) window(partition by k order by x)\n"
            "        m = max(x) window(partition by x)\n        n = count()\n",
            [
                "LAG(ANY_VALUE(`x`)) OVER (PARTITION BY `k` ORDER BY ANY_VALUE(`x`) ASC)",
                "MAX(ANY_VALUE(`x`)) OVER (PARTITION BY ANY_VALUE(`x`) + 0e0)",
                "GROUP BY\n    `x` + 0e0,\n    `k`\n",
                "`by_x` AS (PARTITION BY ANY_VALUE(`x`) + 0e0 ORDER BY `k` ASC)",
            ],
            id="windows over groups",
        ),
        pytest.param(
            "    select distinct x, k\n    order by x, k\n    limit 5\n",
            [
                "    ANY_VALUE(`x`) AS `x`,\n    `k` AS `k`\n",
                "GROUP BY\n    `x` + 0e0,\n    `k`\n",
                "ORDER BY\n    ANY_VALUE(`readings`.`x`) ASC,\n    `k` ASC\nLIMIT 5",
            ],
            id="distinct",
        ),
        pytest.param(
            # The bare key `k` is the name of an output too, which MySQL warns of (1052).
            "    select distinct:\n        k = x\n        K = k\n",
            ["GROUP BY\n    `x` + 0e0,\n    `readings`.`k`"],
            id="distinct under names that differ in case",
        ),
        pytest.param(
            "    select:\n        id\n"
            "        r = rank() window(partition by x, k order by y desc)\n",
            ["OVER (PARTITION BY `x` + 0e0, `k` ORDER BY `y` DESC)"],
            id="partition by",
        ),
        pytest.param(
            "    select n = count_distinct(x, id), one = count_distinct(x)\n",
            ["COUNT(DISTINCT `x` + 0e0, `id`) AS `n`", "COUNT(DISTINCT `x`) AS `one`"],
            id="count_distinct",
        ),
        # MySQL reads an exponent as a DOUBLE, so a key over an Int is one.
        pytest.param(
            "    let z = id * -0.00001\n    group by z, k\n    select k, n = count()\n",
            ["GROUP BY\n    `id` * (-1e-05) + 0e0,\n    `k`"],
            id="group by a number of an exponent",
        ),
        pytest.param(
            "    let z = id * -0.00001\n    select:\n        id\n"
            "        r = rank() window(partition by z order by k)\n",
            ["OVER (PARTITION BY (`id` * (-1e-05)) + 0e0 ORDER BY `k` ASC)"],
            id="partition by a number of an exponent",
        ),
    ],
)
def test_mysql_gives_a_float_key_one_zero(
    tmp_path: Path, body: str, written: list[str]
) -> None:
    """MySQL can keep -0.0 and 0.0 apart in a temporary table, so no Float key reaches one as
    it is; the key is shown by a value of its group."""
    run = cli_public.emit_sql(tmp_path, READINGS + body, "mysql", "--format", "json")
    assert run.code == 0, run.json
    (artifact,) = run.json["artifacts"]
    for part in written:
        assert part in artifact["sql"]
    assert "DISTINCT\n" not in artifact["sql"]


@pytest.mark.parametrize(
    ("value", "double"),
    [
        ("pvariance(half)", True),
        ("min(half)", False),
        ("lag(half, 1, 0.00001) window(order by id)", True),
        ("lag(half, 1, 0.5) window(order by id)", False),
        ("half + None if id > 1 else half", True),
        ("nullif(0.5, x)", False),
        ("nullif(half, nullif(0.5, x))", True),
    ],
)
def test_mysql_gives_a_computed_float_key_one_zero_where_it_is_a_double(
    tmp_path: Path, value: str, double: bool
) -> None:
    """The type that MySQL gives a column of a relation decides, not that of PostgreSQL: only
    a DOUBLE has a -0.0, and a DECIMAL would turn into one."""
    start = READINGS.removesuffix("query result:\n    from readings\n")
    groups = "    group by k\n" if value.endswith("(half)") else ""
    run = cli_public.emit_sql(
        tmp_path,
        start + "table a:\n    from readings\n    select id, x, k, half = id * 0.5\n"
        f"table b:\n    from a\n{groups}    select:\n        k\n        v = {value}\n"
        "query grouped:\n    from b\n    group by v, k\n    select v, k, n = count()\n"
        "query counted:\n    from b\n    select n = count_distinct(v, k)\n"
        "query ranked:\n    from b\n    select r = rank() window(partition by v order by k)\n",
        "mysql",
        "--format",
        "json",
    )
    assert run.code == 0, run.json
    grouped, counted, ranked = (item["sql"] for item in run.json["artifacts"][-3:])
    key = "`v` + 0e0" if double else "`v`"
    assert ("ANY_VALUE(`v`) AS `v`" in grouped) == double
    assert f"GROUP BY\n    {key},\n    `k`" in grouped
    assert f"COUNT(DISTINCT {key}, `k`)" in counted
    assert f"PARTITION BY {key} ORDER BY" in ranked


LOUD = """table loud:
    from users
    select:
        name = upper(email)
        mail = email
        age
"""
# An `any` that reads no column of the query around it.
APART = "any(u.age == 3 for u in users)"
APART_SQL = (
    "EXISTS (SELECT 1 FROM `app`.`users` AS `_pietto_value_1` "
    "WHERE `_pietto_value_1`.`age` = 3)"
)
MARKED = """table marked:
    from users
    select:
        age
        email
        one = 1
        also = 1
        minus = -1
        shown = coalesce(email, "none")
        low = lower(email)
        label = Text(age)
        half = -1.5
        plain = 1.5
        shout = lower("A")
        score = Float(age)
"""
# A user without an email finds no row of `marked`.
MARKS = (
    "    from users\n    let m = marked\n    left join m on users.email == m.email\n"
)
# Two DOUBLE constants of relations that a LEFT JOIN each may find no row in.
HALVES = "".join(
    f"table {name}:\n    from users\n    select:\n        age\n        email\n        half = Float(1)\n"
    for name in ("one", "other")
)
HALVED = (
    "    from users\n    let m = one\n    left join m on users.email == m.email\n"
    "    let o = other\n    left join o on users.age == o.age\n    select:\n"
)
# A relation that shows one such constant.
LATER = f"""{HALVES}table later:
    from users
    let m = one
    left join m on users.email == m.email
    select:
        age = users.age
        email = users.email
        a = m.half
"""
# A key computed from the key of a window, whose column a LEFT JOIN may find no row for.
RAISED = """table scored:
    from users
    select:
        email
        score = coalesce(Float(age), 1.5)
table joined:
    from users
    left join scored on users.email == scored.email
    select:
        score = scored.score
        k = count() window(partition by scored.score)
table raised:
    from joined
    let up = score + 1.0
    let again = score + 1.0
    select:
        k
        up
        n = count() window(partition by {})
"""
UP = "    from users\n    {} for r in raised)\n    select email\n"
# A value that a relation computes from a constant which its JOIN may find no row for.
BETWEEN = """table one:
    from users
    select:
        email
        half = 1.5
table later:
    from users
    let m = one
    {join} join m on users.email == m.email
    select:
        age = users.age
        a = {value}
"""
OTHERWISE = "coalesce(m.half, Float(users.age))"
# The place, the reading query and its SQL.
KNOWN = (
    "is not None",
    "    from later\n    where a is not None\n    select age\n",
    "WHERE `a` IS NOT NULL",
)
LOW = ("<=", "    from later\n    where a <= 1.0\n    select age\n", "WHERE `a` <= 1.0")
SHOWN = (
    "an output",
    "    from later\n    select a, known = a is not None\n",
    "`a` IS NOT NULL AS `known`",
)
KNOWN_IN_ANY = (
    "is not None in an any",
    "    from users\n    where any(r.a is not None for r in later)\n    select age\n",
    "`a` IS NOT NULL",
)
EQUAL_IN_ANY = (
    "== in an any",
    "    from users\n    where any(r.a == Float(users.age) for r in later)\n    select age\n",
    "`a` AS DOUBLE) = ((CAST(`users`.`age` AS DOUBLE)) + 0.0)",
)
# A Float default that three LEFT JOINs of one relation may find no row for.
SCORED = """table scored:
    from users
    select:
        age
        email
        score = coalesce(Float(age), 1.5)
"""
SCORED_THRICE = """    from users
    let m = scored
    let o = scored
    let l = scored
    left join m on users.email == m.email
    left join o on users.age == o.age
    left join l on users.email == l.email
"""
STAMPED = """table stamped:
    from users
    select:
        email
        gone = coalesce(deleted_at, cut)
"""
STAMPS = (
    "    from users\n    let g = stamped\n    left join g on users.email == g.email\n"
)
COUNTS = """table counts:
    from users
    group by:
        email
    select:
        email
        n = count()
table known:
    from users
    let c = counts
    inner join c on users.email == c.email
    select:
        age = users.age
        n = c.n
"""
JOIN_LOUD = "    from users\n    let l = loud\n    inner join l on users.age == l.age\n"
EVERY_ROW = "\nLIMIT 18446744073709551615\n)"


def without_copies(sql: str) -> str:
    """The statement with each copy of a CTE's SQL, which a read of a relation that MySQL
    keeps stands in, read by the CTE's name again (its definition stays in the WITH list)."""
    if not sql.startswith("WITH "):
        return sql
    head, final = sql.removeprefix("WITH ").rsplit("\n)\n", 1)
    parts = [part.split(" AS (\n", 1) for part in head.split("\n),\n")]
    bodies = [body for _, body in parts]
    for name, body in reversed(parts):
        copy = body if body.endswith(EVERY_ROW[1:-2]) else body + EVERY_ROW[:-2]
        for form, read in ((f"(\n{copy}\n) AS {name}", name), (f"(\n{copy}\n)", name)):
            bodies = [item.replace(form, read) for item in bodies]
            final = final.replace(form, read)
    pairs = [f"{name} AS (\n{body}\n)" for (name, _), body in zip(parts, bodies)]
    return "WITH " + ",\n".join(pairs) + "\n" + final


@pytest.mark.parametrize(
    ("before", "body", "limited", "written"),
    [
        # A HAVING reads a key by MIN where MySQL would miss it.
        pytest.param(
            LOUD,
            "    from loud\n    group by:\n        name\n"
            '    select:\n        who = name\n        n = count()\n    having who == "A"\n',
            [],
            "HAVING\n    MIN(ANY_VALUE(`name`)) = 'A'",
            id="having under another label",
        ),
        pytest.param(
            LOUD + "table again:\n    from loud\n    select:\n        who = name\n",
            "    from again\n    group by:\n        who\n"
            '    select:\n        x = lower(who)\n        n = count()\n    having x == "a"\n',
            [],
            f"HAVING\n    {mysql_lower('MIN(ANY_VALUE(`who`))')} = 'a'",
            id="having inside an output, through a plain column",
        ),
        pytest.param(
            LOUD,
            JOIN_LOUD + "    group by:\n        l.name\n"
            '    select:\n        who = l.name\n        n = count()\n    having who == "A" or n > 1\n',
            [],
            "HAVING\n    (MIN(ANY_VALUE(`l`.`name`)) = 'A') OR (COUNT(*) > 1)",
            id="having beside an aggregate",
        ),
        pytest.param(
            "table pairs:\n    from users\n    let u = users\n    full join u on users.age == u.age\n"
            "    select:\n        years = coalesce(u.age, 0)\n",
            "    from pairs\n    group by:\n        years\n"
            "    select:\n        x = years\n        n = count()\n    having x > 1\n",
            [],
            "HAVING\n    MIN(`years`) > 1",
            id="having on a FULL JOIN relation",
        ),
        pytest.param(
            "table flags:\n    from users\n    select:\n        old = any(u.age > 99 for u in users)\n",
            "    from flags\n    group by:\n        old\n"
            "    select:\n        x = old\n        n = count()\n    having x\n",
            [],
            "HAVING\n    MIN(`old`)",
            id="having on an any without a field",
        ),
        pytest.param(
            "",
            "    from users\n    let u = users\n    inner join u on users.age == u.age\n"
            "    group by:\n        users.email\n        u.email\n"
            '    select:\n        who = lower(u.email)\n        n = count()\n    having who == "a"\n',
            [],
            f"HAVING\n    {mysql_lower('MIN(ANY_VALUE(`u`.`email`))')} = 'a'",
            id="having on one of two keys of one name",
        ),
        pytest.param(
            LOUD,
            "    from loud\n    group by:\n        name\n"
            '    select:\n        name\n        n = count()\n    having name == "A"\n',
            [],
            "HAVING\n    `name` = 'A'",
            id="unchanged: having under its own label",
        ),
        pytest.param(
            LOUD,
            JOIN_LOUD + "    group by:\n        l.name\n"
            '    select:\n        who = l.name\n        n = count()\n    having who == "A"\n',
            [],
            "HAVING\n    `l`.`name` = 'A'",
            id="unchanged: having on a selected key of a joined relation",
        ),
        pytest.param(
            COUNTS,
            "    from counts\n    group by:\n        n\n"
            "    select:\n        size = n\n        m = count()\n    having size > 1\n",
            [],
            "HAVING\n    `n` > 1",
            id="unchanged: having on a grouped relation",
        ),
        # No output takes the place of a key.
        pytest.param(
            LOUD,
            "    from loud\n    group by:\n        mail\n        age\n"
            "    select:\n        who = mail\n        mail = age\n        n = count()\n",
            [],
            "FROM `loud` AS `loud`\nGROUP BY\n    `loud`.`mail`,\n    `age`",
            id="a key whose name is another output",
        ),
        pytest.param(
            LOUD,
            "    from loud\n    group by:\n        mail\n        age\n"
            "    select:\n        mail\n        Mail = age\n        n = count()\n",
            [],
            "GROUP BY\n    `loud`.`mail`,\n    `age`",
            id="a key whose name two outputs have but for case",
        ),
        pytest.param(
            LOUD,
            "    from loud\n    select:\n        age = mail\n"
            "        n = count() window(partition by age)\n",
            [],
            "COUNT(*) OVER (PARTITION BY `loud`.`age`) AS `n`",
            id="a window key whose name is another output",
        ),
        pytest.param(
            LOUD,
            JOIN_LOUD + "    group by:\n        users.email\n        l.mail\n"
            "    select:\n        email = l.mail\n        n = count()\n",
            [],
            "FROM `app`.`users` AS `__pietto_input`\n"
            "INNER JOIN `loud` AS `l` ON `__pietto_input`.`age` = `l`.`age`\n"
            "GROUP BY\n    `__pietto_input`.`email`,\n    `l`.`mail`",
            id="a key of a table that the other relation reads too",
        ),
        pytest.param(
            LOUD,
            JOIN_LOUD + "    select:\n        age = l.mail\n    order by users.age\n",
            [],
            "ORDER BY\n    `__pietto_input`.`age` ASC",
            id="an ORDER BY key of such a table",
        ),
        # A row that an outer JOIN leaves out keeps its NULL.
        pytest.param(
            MARKED,
            "    from marked\n    let m = marked\n    left join m on marked.email == m.email\n"
            "    group by:\n        marked.one\n        m.one\n"
            "    select:\n        a = marked.one\n        b = m.one\n        n = count()\n",
            ["marked"],
            "GROUP BY\n    `marked`.`one`,\n    `m`.`one`",
            id="one constant as two keys",
        ),
        pytest.param(
            MARKED,
            MARKS
            + "    where m.one == users.age\n    select:\n        age = users.age\n",
            ["marked"],
            "WHERE `m`.`one` = `users`.`age`",
            id="a constant compared with a column",
        ),
        pytest.param(
            MARKED,
            MARKS + "    let u = users\n    inner join u on m.one == u.age\n"
            "    select:\n        age = u.age\n",
            ["marked"],
            "INNER JOIN `app`.`users` AS `u` ON `m`.`one` = `u`.`age`",
            id="a constant in a later ON",
        ),
        pytest.param(
            MARKED,
            MARKS
            + "    where m.one in (users.age)\n    select:\n        age = users.age\n",
            ["marked"],
            "WHERE `m`.`one` IN (`users`.`age`)",
            id="a constant in an in with one option",
        ),
        pytest.param(
            "table mails:\n    from users\n    select:\n        age\n        email\n"
            '        mail = coalesce(email, "none")\n'
            "table both:\n    from users\n    let s = mails\n    left join s on users.email == s.email\n"
            '    select:\n        age = users.age\n        one = coalesce(s.email, "none")\n'
            "        two = s.mail\n",
            "    from both\n    group by:\n        one\n        two\n"
            "    select:\n        one\n        two\n        n = count()\n",
            ["both"],
            "GROUP BY\n    `one`,\n    `two`",
            id="two keys that are one expression after the merges",
        ),
        pytest.param(
            MARKED,
            MARKS + "    select:\n        old = any(u.age == m.one for u in users)\n",
            ["marked"],
            "WHERE `_pietto_value_1`.`age` = `m`.`one`) AS `old`",
            id="a constant in an any",
        ),
        pytest.param(
            MARKED
            + "table flags:\n    from marked\n    select:\n        email\n        one\n"
            "        old = any(u.age == marked.one for u in users)\n",
            "    from users\n    let f = flags\n    left join f on users.email == f.email\n"
            "    where f.one == users.age\n    select:\n        age = users.age\n",
            ["flags"],
            "WHERE `f`.`one` = `users`.`age`",
            id="a constant of a relation whose any reads only constants",
        ),
        pytest.param(
            MARKED,
            MARKS + "    where m.minus is None\n    select:\n        age = users.age\n",
            ["marked"],
            "WHERE `m`.`minus` IS NULL",
            id="a computed constant in a condition",
        ),
        pytest.param(
            MARKED,
            MARKS + "    let u = users\n    full join u on m.minus == u.age\n"
            "    select:\n        age = u.age\n",
            ["marked"],
            "WHERE `m`.`minus` IS NULL\n) AS `__pietto_full`",
            id="a computed constant as the key of a FULL JOIN",
        ),
        pytest.param(
            MARKED + "table sums:\n" + MARKS + "    group by:\n        m.shown\n"
            "    select:\n        who = m.shown\n        n = count()\n",
            '    from sums\n    where who == "none"\n    select:\n        n\n',
            ["sums"],
            "WHERE `who` = 'none'",
            id="a condition on a computed key of a grouped relation",
        ),
        pytest.param(
            MARKED,
            MARKS + "    select:\n        who = m.shown\n"
            "        n = count() window(partition by m.shown)\n"
            '    qualify who == "none"\n',
            ["__pietto_qualify"],
            "WHERE\n    `who` = 'none'",
            id="a QUALIFY on a computed key of a window",
        ),
        pytest.param(
            MARKED,
            MARKS + "    let u = users\n    full join u on users.age == u.age\n"
            '    where m.shown == "none"\n    select:\n        age = u.age\n',
            ["__pietto_full"],
            "WHERE `__pietto_full`.`__pietto_full_1` = 'none'",
            id="a condition on a computed column after a FULL JOIN",
        ),
        pytest.param(
            MARKED + "table sums:\n" + MARKS + "    group by:\n        m.low\n"
            "    select:\n        who = m.low\n        n = count()\n",
            '    from sums\n    where who == "none"\n    select:\n        n\n',
            [],
            "WHERE `who` = 'none'",
            id="unchanged: a key that is NULL for a NULL",
        ),
        pytest.param(
            MARKED + "table sums:\n" + MARKS + "    group by:\n        m.label\n"
            "    select:\n        who = m.label\n        n = count()\n",
            '    from sums\n    where who == "3"\n    select:\n        n\n',
            [],
            "WHERE `who` = '3'",
            id="unchanged: a cast that is NULL for a NULL",
        ),
        pytest.param(
            MARKED,
            MARKS
            + "    where m.one == 1 or m.one is None\n    select:\n        age = users.age\n",
            [],
            "WHERE (`m`.`one` = 1) OR (`m`.`one` IS NULL)",
            id="unchanged: a constant compared with a literal",
        ),
        pytest.param(
            MARKED,
            MARKS + '    where m.email == "a" and m.minus < users.age\n'
            "    select:\n        age = users.age\n",
            [],
            "WHERE (`m`.`email` = 'a') AND (`m`.`minus` < `users`.`age`)",
            id="unchanged: an outer JOIN that a condition makes inner",
        ),
        pytest.param(
            MARKED,
            MARKS + "    let u = users\n    inner join u on u.email == m.email\n"
            "    where m.minus < u.age\n    select:\n        age = u.age\n",
            [],
            "WHERE `m`.`minus` < `u`.`age`",
            id="unchanged: an outer JOIN that a later inner JOIN makes inner",
        ),
        pytest.param(
            MARKED
            + "table joined:\n"
            + MARKS
            + "    select:\n        age = users.age\n"
            "        city = m.email\n        one = m.one\n",
            '    from joined\n    where city == "a" and one == age\n    select:\n        age\n',
            [],
            "WHERE (`city` = 'a') AND (`one` = `age`)",
            id="unchanged: an outer JOIN that a condition of a reader makes inner",
        ),
        pytest.param(
            MARKED,
            MARKS + "    group by:\n        m.one\n        m.also\n"
            "    select:\n        a = m.one\n        b = m.also\n        n = count()\n",
            [],
            "GROUP BY\n    `m`.`one`,\n    `m`.`also`",
            id="unchanged: two equal constants of one input as keys",
        ),
        pytest.param(
            MARKED,
            "    from marked\n    let m = marked\n    left join m on marked.email == m.email\n"
            "    select:\n        a = marked.one\n        b = m.one\n        years = marked.age\n"
            "    order by a, b, years\n    limit 3\n",
            ["marked"],
            "ORDER BY\n    `marked`.`one` ASC,\n    `m`.`one` ASC",
            id="one constant as two ORDER BY keys",
        ),
        pytest.param(
            MARKED,
            "    from marked\n    let m = marked\n    left join m on marked.email == m.email\n"
            "    let a = marked.one + 0\n    let b = m.one + 0\n"
            "    group by:\n        a\n        b\n"
            "    select:\n        x = a\n        y = b\n        n = count()\n",
            ["marked"],
            "GROUP BY\n    `marked`.`one` + 0,\n    `m`.`one` + 0",
            id="a computed key over such a column",
        ),
        pytest.param(
            MARKED,
            "    from marked\n    let m = marked\n    left join m on marked.email == m.email\n"
            "    select:\n        a = marked.one * 2\n        b = m.one * 2\n"
            "        years = marked.age\n    order by a, b, years\n    limit 3\n",
            ["marked"],
            "ORDER BY\n    `marked`.`one` * 2 ASC,\n    `m`.`one` * 2 ASC",
            id="an ORDER BY key computed over such a column",
        ),
        pytest.param(
            STAMPED,
            STAMPS + "    select:\n        late = g.gone >= users.deleted_at\n",
            ["stamped"],
            "`g`.`gone` >= `users`.`deleted_at` AS `late`",
            id="a Timestamp column within an expression",
        ),
        pytest.param(
            STAMPED
            + "table again:\n"
            + STAMPS
            + "    select:\n        email = users.email\n        gone = g.gone\n",
            "    from again\n    where gone >= cut\n    select:\n        email\n",
            ["stamped"],
            "WHERE `gone` >= TIMESTAMP '2020-03-01 10:00:00.000000'",
            id="a Timestamp column within an expression, a relation later",
        ),
        pytest.param(
            STAMPED,
            STAMPS + "    select:\n        last = max(g.gone)\n",
            ["stamped"],
            "MAX(`g`.`gone`) AS `last`",
            id="the largest of such a Timestamp column",
        ),
        pytest.param(
            MARKED,
            MARKS
            + "    select:\n        most = max(m.minus) window(partition by users.age)\n",
            ["marked"],
            "MAX(`m`.`minus`) OVER (PARTITION BY `users`.`age`) AS `most`",
            id="the largest of such a column over a window",
        ),
        pytest.param(
            STAMPED,
            STAMPS
            + "    select:\n        gone = g.gone\n        none = g.gone is None\n",
            [],
            "`g`.`gone` IS NULL AS `none`",
            id="unchanged: a Timestamp column as it is or under is None",
        ),
        # MySQL computes the first value of these once and, but for the COALESCE, takes the
        # `nullif` of it and a DOUBLE for NULL.
        *(
            pytest.param(MARKED, body, [], written, id=f"nullif: {id}")
            for id, body, written in (
                (
                    "a computed constant",
                    "    from marked\n    where nullif(half, score) is None\n    select age\n",
                    "WHERE COALESCE(NULLIF(CAST(`half` AS DOUBLE), `score`)) IS NULL",
                ),
                (
                    "an expression over constants",
                    "    from marked\n    where nullif(-plain + one, score) is None\n    select age\n",
                    "WHERE COALESCE(NULLIF(CAST(((-`plain`) + `one`) AS DOUBLE), `score`)) IS NULL",
                ),
                (
                    "a computed constant in an any",
                    "    from users\n    where any(nullif(r.half, r.score) is not None for r in marked)\n"
                    "    select age\n",
                    "`half` AS DOUBLE), `_pietto_value_1`.`score`)) IS NOT NULL",
                ),
                (
                    "an expression in an any",
                    "    from users\n    where any(nullif(abs(r.plain), r.score) is None for r in marked)\n"
                    "    select age\n",
                    "COALESCE(NULLIF(CAST(ABS(`_pietto_value_1`.`plain`) AS DOUBLE), ",
                ),
                (
                    "a constant behind a JOIN",
                    "    from users\n    let m = marked\n    inner join m on users.email == m.email\n"
                    "    where nullif(m.half, Float(users.age)) is None\n    select age = users.age\n",
                    "WHERE COALESCE(NULLIF(CAST(`m`.`half` AS DOUBLE), (CAST(`users`.`age` AS DOUBLE)))) IS NULL",
                ),
                (
                    "within the second value of another",
                    "    from marked\n    select z = nullif(score, nullif(half, nullif(-plain, score)))\n",
                    "NULLIF(`score`, COALESCE(NULLIF(CAST(`half` AS DOUBLE), COALESCE(NULLIF(CAST((-`plain`) AS DOUBLE), `score`)))))",
                ),
                (
                    "a GROUP BY key and its output",
                    "    from marked\n    let z = nullif(-one, age)\n    group by z\n    select z, n = count()\n",
                    "GROUP BY\n    COALESCE(NULLIF((CAST(0 AS SIGNED) - `one`), `age`))",
                ),
                (
                    "a constant that an any picks",
                    f"    from marked\n    where nullif(half if {APART} else 2.5, score) is None\n    select age\n",
                    f"WHERE COALESCE(NULLIF(CAST((CASE WHEN {APART_SQL} THEN `half` ELSE 2.5 END) AS DOUBLE), `score`)) IS NULL",
                ),
                (
                    "a constant that a not any picks",
                    f"    from marked\n    where nullif(half if not {APART} else 2.5, score) is not None\n    select age\n",
                    f"WHERE COALESCE(NULLIF(CAST((CASE WHEN (NOT {APART_SQL}) THEN `half` ELSE 2.5 END) AS DOUBLE), `score`)) IS NOT NULL",
                ),
                (
                    "an any that reads another constant",
                    "    from marked\n    where nullif(half if any(o.score == marked.plain for o in marked) else 2.5, score) is None\n    select age\n",
                    "WHERE COALESCE(NULLIF(CAST((CASE WHEN EXISTS (SELECT 1 FROM `marked` AS `_pietto_value_1` WHERE "
                    "(`_pietto_value_1`.`score` + 0.0) = CAST(`marked`.`plain` AS DOUBLE)) THEN `half`",
                ),
                (
                    "a constant that an any picks, in an on",
                    "    from users\n    let m = marked\n    left join m on users.email == m.email and "
                    f"nullif(m.half if {APART} else 2.5, m.score) is None\n    select age = users.age\n",
                    f"AND (COALESCE(NULLIF(CAST((CASE WHEN {APART_SQL} THEN `m`.`half` ELSE 2.5 END) AS DOUBLE), `m`.`score`)) IS NULL)",
                ),
                (
                    "a constant that an any picks, in a condition",
                    f"    from marked\n    select age, a = 1 if nullif(half if {APART} else 2.5, score) is None else 2\n",
                    f"CASE WHEN (COALESCE(NULLIF(CAST((CASE WHEN {APART_SQL} THEN `half` ELSE 2.5 END) AS DOUBLE), `score`)) IS NULL) THEN 1",
                ),
                (
                    "a constant that an any picks, in a key",
                    f"    from marked\n    let z = nullif(half if {APART} else 2.5, score) is None\n"
                    "    group by z\n    select z, n = count()\n    having n > 1\n",
                    f"GROUP BY\n    COALESCE(NULLIF(CAST((CASE WHEN {APART_SQL} THEN `half` ELSE 2.5 END) AS DOUBLE), `score`)) IS NULL\n",
                ),
                (
                    "a constant that an any picks, in a qualify",
                    f"    from marked\n    let known = {APART}\n    select:\n        age\n        r = rank() window(order by age)\n"
                    "    qualify nullif(half if known else 2.5, score) is None\n",
                    f"COALESCE(NULLIF(CAST((CASE WHEN {APART_SQL} THEN `__pietto_qualify_0` ELSE 2.5 END) AS DOUBLE), `__pietto_qualify_1`)) IS NULL",
                ),
                (
                    "unchanged: an any that reads the row",
                    "    from marked\n    where nullif(half if any(u.age == marked.age for u in users) else 2.5, score) is None\n    select age\n",
                    "`marked`.`age`) THEN `half` ELSE 2.5 END) AS DOUBLE), `score`) IS NULL",
                ),
                (
                    "unchanged: a literal of the relation below",
                    "    from marked\n    where nullif(plain, score) is None\n    select age\n",
                    "WHERE NULLIF(CAST(`plain` AS DOUBLE), `score`) IS NULL",
                ),
                (
                    "unchanged: a column beside a constant",
                    "    from marked\n    where nullif(score + half, score) is None\n    select age\n",
                    "WHERE NULLIF((`score` + `half`), `score`) IS NULL",
                ),
                (
                    "unchanged: a Text constant",
                    "    from marked\n    where nullif(shout, email) is None\n    select age\n",
                    "WHERE NULLIF(`shout`, `email`) IS NULL",
                ),
            )
        ),
        *(
            pytest.param(
                f"table fixed:\n    from users\n    select email, k = {value}\n"
                "table totals:\n    from users\n    group by email\n    select email, t = sum(age)\n",
                "    from fixed\n    let w = totals\n    inner join w on fixed.email == w.email\n"
                "    where nullif(fixed.k, w.t) is None\n    select email = fixed.email\n",
                [],
                "WHERE COALESCE(NULLIF(`fixed`.`k`, `w`.`t`)) IS NULL",
                id=f"nullif: {value} beside a sum of an Int",
            )
            for value in ("-2", "1 + 1", 'len("ab")')
        ),
        pytest.param(
            MARKED
            + "table later:\n    from marked\n    select age, a = nullif(half, score)\n"
            + "table known:\n    from later\n    select age, z = a is None\n",
            "    from known\n    where z\n    select age\n",
            [],
            "COALESCE(NULLIF(CAST(`half` AS DOUBLE), `score`)) AS `a`",
            id="nullif: tested one relation further",
        ),
        # MySQL takes no hash index for a sorted one.
        pytest.param(
            COUNTS + "table sizes:\n    from counts\n    group by:\n        email\n"
            "    select:\n        email\n        size = count()\n",
            "    from known\n    let s = sizes\n    cross join s\n"
            "    select:\n        n = known.n\n        size = s.size\n",
            [],
            "FROM `counts`\nGROUP BY\n    `email`,\n    COALESCE(`email`, `email`)",
            id="groups of a relation that is looked up by the key",
        ),
        pytest.param(
            COUNTS + "table first:\n    from counts\n    select:\n        email\n"
            "    order by email desc\n    limit 1\n",
            "    from known\n    let f = first\n    cross join f\n"
            "    select:\n        n = known.n\n        email = f.email\n",
            [],
            "ORDER BY\n    COALESCE(`email`, `email`) DESC\nLIMIT 1",
            id="top rows of such a relation",
        ),
        pytest.param(
            COUNTS,
            "    from users\n    let c = counts\n    inner join c on users.email == c.email\n"
            "    let d = counts\n    inner join d on c.email == d.email\n"
            "    select:\n        e = c.email\n        a = users.age\n"
            "    order by e desc, a\n    limit 1\n",
            [],
            "ORDER BY\n    COALESCE(`c`.`email`, `c`.`email`) DESC,\n    `users`.`age` ASC",
            id="top rows of such a relation beside a key of another table",
        ),
        pytest.param(
            COUNTS,
            "    from users\n    let c = counts\n    inner join c on users.email == c.email\n"
            "    let d = counts\n    inner join d on c.email == d.email\n"
            "    group by:\n        c.email\n        users.age\n"
            "    select:\n        e = c.email\n        a = users.age\n        n = count()\n"
            "    order by e desc, a\n    limit 2\n",
            [],
            "GROUP BY\n    `c`.`email`,\n    `users`.`age`,\n    COALESCE(`c`.`email`, `c`.`email`)",
            id="top groups of such a relation beside a key of another table",
        ),
        pytest.param(
            COUNTS,
            "    from known\n    let c = counts\n    inner join c on known.n == c.n\n"
            "    let d = counts\n    inner join d on d.n < known.age\n"
            "    select:\n        email = d.email\n",
            None,
            "INNER JOIN `counts` AS `d` ON COALESCE(`d`.`n`, `d`.`n`) < `known`.`age`",
            id="a range of such a relation",
        ),
        pytest.param(
            COUNTS,
            "    from known\n    let c = counts\n    inner join c on known.n == c.n\n"
            "    let d = counts\n    inner join d on d.n == known.n and d.email is not None\n"
            "    select:\n        email = d.email\n",
            None,
            "AND (COALESCE(`d`.`email`, `d`.`email`) IS NOT NULL)",
            id="a test for None of such a relation",
        ),
        pytest.param(
            COUNTS,
            "    from known\n    let c = counts\n    inner join c on known.n == c.n\n"
            "    select:\n        n = known.n\n        other = any(x.n != 1 for x in counts)\n",
            None,
            "WHERE COALESCE(`_pietto_value_1`.`n`, `_pietto_value_1`.`n`) <> 1) AS `other`",
            id="an inequality of such a relation in an any",
        ),
        pytest.param(
            COUNTS,
            "    from known\n    let c = counts\n    inner join c on known.n == c.n\n"
            "    where c.n > 1\n    group by:\n        known.age\n"
            "    select:\n        age = known.age\n        n = count()\n",
            [],
            "WHERE `c`.`n` > 1\nGROUP BY\n    `known`.`age`",
            id="unchanged: other keys and a range of constants",
        ),
        # A Float key is a sum, which MySQL takes for another sum of the same value.
        pytest.param(
            HALVES,
            HALVED.replace("    select:\n", "")
            + "    group by:\n        m.half\n        o.half\n"
            "    select:\n        a = m.half\n        b = o.half\n        n = count()\n",
            ["other"],
            "GROUP BY\n    `m`.`half` + 0e0,\n    `o`.`half` + 0e0",
            id="groups over two Float constants",
        ),
        pytest.param(
            HALVES,
            HALVED + "        a = count() window(partition by m.half)\n"
            "        b = count() window(partition by o.half)\n",
            ["other"],
            "COUNT(*) OVER (PARTITION BY `m`.`half` + 0e0) AS `a`,\n"
            "    COUNT(*) OVER (PARTITION BY `o`.`half` + 0e0) AS `b`",
            id="two windows over Float constants",
        ),
        pytest.param(
            HALVES,
            HALVED.replace("let o = other", "let o = one")
            + "        a = count() window(partition by m.half)\n"
            "        b = count() window(partition by o.half)\n",
            ["one"],
            "COUNT(*) OVER (PARTITION BY `o`.`half` + 0e0) AS `b`",
            id="two windows over a Float constant of one relation joined twice",
        ),
        pytest.param(
            HALVES.replace(
                "table other:\n    from users", "table other:\n    from one"
            ),
            HALVED + "        a = count() window(partition by m.half)\n"
            "    qualify count() window(partition by o.half) > 2\n",
            ["other"],
            "(PARTITION BY `m`.`half` + 0e0)",
            id="a QUALIFY beside such a window, through another relation",
        ),
        pytest.param(
            HALVES
            + f"table later:\n{HALVED}        email = users.email\n        a = m.half\n        b = o.half\n",
            "    from later\n    let by_a = window(partition by a)\n"
            "    let by_b = window(partition by b)\n"
            "    select:\n        email\n        n = count() window by_a\n"
            "        m = count() window by_b\n",
            ["later"],
            "    `by_a` AS (PARTITION BY `a` + 0e0),\n    `by_b` AS (PARTITION BY `b` + 0e0)",
            id="named windows over two such columns of one relation",
        ),
        pytest.param(
            HALVES,
            HALVED + "        a = users.age\n        b = o.half\n"
            "        n = count() window(partition by users.age order by m.half)\n",
            [],
            "OVER (PARTITION BY `users`.`age` ORDER BY `m`.`half` ASC",
            id="unchanged: such a constant as an ORDER BY key of a window",
        ),
        pytest.param(
            HALVES,
            HALVED.replace("left", "inner")
            + "        a = count() window(partition by m.half)\n"
            "        b = count() window(partition by o.half)\n",
            [],
            "COUNT(*) OVER (PARTITION BY `o`.`half` + 0e0) AS `b`",
            id="unchanged: such windows where no row is left out",
        ),
        # MySQL holds 1.5 as a DECIMAL, which has one zero: the key is the column.
        pytest.param(
            HALVES.replace("Float(1)", "1.5"),
            HALVED.replace("    select:\n", "")
            + "    group by:\n        m.half\n        o.half\n"
            "    select:\n        a = m.half\n        b = o.half\n        n = count()\n",
            ["other"],
            "GROUP BY\n    `m`.`half`,\n    `o`.`half`",
            id="groups over two exact constants",
        ),
        pytest.param(
            HALVES.replace("Float(1)", "1.5"),
            HALVED + "        a = count() window(partition by m.half)\n"
            "        b = count() window(partition by o.half)\n",
            [],
            "COUNT(*) OVER (PARTITION BY `o`.`half`) AS `b`",
            id="unchanged: two windows over exact constants",
        ),
        pytest.param(
            HALVES,
            HALVED + "        a = count() window(partition by m.half)\n"
            "        b = sum(users.age) window(partition by m.half, users.age)\n"
            "        c = o.half\n",
            [],
            "OVER (PARTITION BY `m`.`half` + 0e0, `users`.`age`)",
            id="unchanged: one such constant as the key of two windows",
        ),
        # One such column is one key wherever the query names it.
        pytest.param(
            LATER,
            "    from later\n    select:\n        email\n"
            "        n = count() window(partition by a)\n"
            "        m = max(age) window(partition by later.a)\n",
            [],
            "MAX(`age`) OVER (PARTITION BY `later`.`a` + 0e0)",
            id="unchanged: two windows over one such column of a relation",
        ),
        pytest.param(
            LATER,
            "    from later\n    group by a\n    select:\n        shown = a\n"
            "        n = count()\n        m = max(n) window(partition by shown)\n",
            [],
            "OVER (PARTITION BY ANY_VALUE(`a`) + 0e0) AS `m`",
            id="unchanged: groups and a window over one such column",
        ),
        pytest.param(
            LATER,
            SCORED_THRICE.replace("scored", "later")
            + "    select:\n        b = o.a\n        c = l.a\n"
            "        n = count() window(partition by m.a)\n"
            "        r = max(users.age) window(partition by m.a)\n",
            [],
            "MAX(`users`.`age`) OVER (PARTITION BY `m`.`a` + 0e0)",
            id="unchanged: two such windows of a query that reads the relation three times",
        ),
        *(
            pytest.param(
                RAISED.format(key),
                "    from raised\n    where up > 1.0 or up is None\n    select k, n\n",
                ["joined"],
                f"COUNT(*) OVER (PARTITION BY ({field} + 1.0) + 0e0) AS `n`",
                id=f"a test of a window key that is spelled {key}",
            )
            for key, field in (
                ("up", "`score`"),
                ("again", "`score`"),
                ("score + 1.0", "`score`"),
                ("joined.score + 1.0", "`joined`.`score`"),
            )
        ),
        # MySQL 8.4.12 returned other rows for this form without the LIMIT.
        pytest.param(
            RAISED.format("again")
            .replace("coalesce(Float(age), 1.5)", "coalesce(age, 7)")
            .replace("score + 1.0", "coalesce(score, 0)"),
            "    from raised\n    where up > 1\n    select k, n\n",
            ["joined"],
            "COUNT(*) OVER (PARTITION BY COALESCE(`score`, 0)) AS `n`",
            id="a test of an Int window key that is spelled again",
        ),
        # Such a key that an `any` tests.
        *(
            pytest.param(
                RAISED.format("up")
                .replace("coalesce(Float(age), 1.5)", "coalesce(age, 7)")
                .replace("score + 1.0", "coalesce(score, 0)"),
                body,
                ["joined"],
                "EXISTS (SELECT 1 FROM `raised` AS ",
                id=f"a test of an Int window key in {place}",
            )
            for place, body in (
                ("an any", UP.format("where any(r.up == 0")),
                (
                    "a not any",
                    UP.format("where not any(r.up == 0 and r.k == users.age"),
                ),
                (
                    "the any of an output",
                    "    from users\n    select up = any(r.up == 0 for r in raised)\n",
                ),
                (
                    "the any of a JOIN",
                    "    from users\n    let m = users\n    left join m on users.age == m.age"
                    " and any(r.up == 0 for r in raised)\n    select email = m.email\n",
                ),
            )
        ),
        # A relation between computes a value from a constant that its JOIN may find no row for,
        # or an `any` reads it.
        *(
            pytest.param(
                BETWEEN.format(join=join, value=value).replace("1.5", half),
                body,
                kept,
                written,
                id=("" if kept else "unchanged: ")
                + f"{half}, {join}, {value}, {place}",
            )
            for half, join, value, place, body, written, kept in (
                ("-1.5", "left", OTHERWISE, *KNOWN, ["later"]),
                ("1.0 + 0.5", "left", "m.half + Float(users.age)", *KNOWN, ["later"]),
                ("-1.5", "left", OTHERWISE, *LOW, ["later"]),
                ("-1.5", "left", OTHERWISE, *KNOWN_IN_ANY, ["later"]),
                ("-1.5", "left", "m.half", *KNOWN_IN_ANY, ["later"]),
                ("1.5", "left", "m.half", *EQUAL_IN_ANY, ["later"]),
                (
                    "-1.5",
                    "inner",
                    "nullif(m.half, Float(users.age))",
                    *KNOWN[:2],
                    "COALESCE(NULLIF(CAST(`m`.`half` AS DOUBLE), (CAST(`users`.`age` AS DOUBLE)))) AS `a`",
                    [],
                ),
                ("1.5", "left", OTHERWISE, *KNOWN, []),
                ("1.5", "left", "m.half", *KNOWN_IN_ANY, []),
                ("-1.5", "left", OTHERWISE, *SHOWN, []),
                ("-1.5", "inner", OTHERWISE, *KNOWN, []),
            )
        ),
        pytest.param(
            STAMPED
            + "table again:\n"
            + STAMPS
            + "    select:\n        email = users.email\n        gone = g.gone\n",
            "    from users\n    where any(r.gone >= cut for r in again)\n    select email\n",
            ["stamped"],
            "`gone` >= TIMESTAMP '2020-03-01 10:00:00.000000'",
            id="a Timestamp column that an any compares",
        ),
        # A relation that ends with the LIMIT cannot be read three times.
        pytest.param(
            SCORED,
            SCORED_THRICE + "    select:\n        b = o.score\n        c = l.score\n"
            "        n = count() window(partition by m.score)\n",
            [],
            "OVER (PARTITION BY `m`.`score` + 0e0) AS `n`",
            id="unchanged: a window over a Float default of a relation read three times",
        ),
        pytest.param(
            SCORED,
            SCORED_THRICE + "    group by m.score\n    select:\n        a = m.score\n"
            "        b = max(o.score)\n        c = max(l.score)\n        n = count()\n",
            [],
            "GROUP BY\n    `m`.`score` + 0e0",
            id="unchanged: groups over a Float default of a relation read three times",
        ),
        pytest.param(
            "",
            "    from users\n    group by:\n        age\n    select:\n        age\n"
            "        n = count_distinct(email)\n        m = count() window(order by age)\n",
            [],
            "GROUP BY\n    `age`,\n    COALESCE(`age`, `age`)",
            id="count_distinct beside a window",
        ),
    ],
)
def test_a_reader_keeps_the_meaning_of_the_relations_it_reads(
    tmp_path: Path, before: str, body: str, limited: list[str] | None, written: str
) -> None:
    """MySQL merges a CTE into its reader, where the CTE's columns are no columns any more,
    and hashes one that it keeps. Where it would then refuse the statement or return other
    rows than PostgreSQL, the SQL takes another form, and else the plain one. A relation
    that MySQL keeps and the statement reads twice is read through copies of its SQL, and
    one read three times is refused (`limited` None); the forms are those of the SQL
    without the copies."""
    run = cli_public.emit_sql(
        tmp_path,
        SOURCE + before + "query result:\n" + body,
        "mysql",
        "--format",
        "json",
    )

    if limited is None:
        assert run.code == 1, run.json
        (message,) = [item["message"] for item in run.json["diagnostics"]]
        assert "reads relation counts more than once" in message
        return
    assert run.code == 0, run.json
    sql = without_copies(run.json["artifacts"][-1]["sql"])
    assert written in sql
    # The CTEs and derived tables that end with MySQL's largest LIMIT.
    parts = sql.split(EVERY_ROW)
    names = [
        after.split("`")[1]
        if after.startswith(" AS ")
        else re.findall(r"^(?:WITH )?`(\w+)` AS \($", part, re.M)[-1]
        for part, after in pairwise(parts)
    ]
    assert names == limited


SCORED = SOURCE.replace("    age: Int\n", "    age: Int\n    score: Float\n")
_SCORES = "((`o`.`score` >= `users`.`score`) AND (`o`.`score` <= `users`.`score`)) AND ((`o`.`score` + 0.0) = (`users`.`score` + 0.0))"
_SUMS = "(`_pietto_value_1`.`score` + 0.0) = (`users`.`score` + 0.0)"
_AGE = "CAST(`age` AS DOUBLE)"


@pytest.mark.parametrize(
    ("body", "tail", "plain", "written"),
    [
        # Two columns: the range for an index AND the sums for a hash JOIN.
        (
            "    let o = users\n    left join o on o.score == users.score\n",
            "    order by users.age desc\n",
            "`o`.`score` = `users`.`score`",
            _SCORES,
        ),
        # In an `any` they are sums in every statement (`Ctes::zeros_apart`).
        (
            "    where any(o.score == users.score for o in users)\n",
            "    order by users.age\n",
            _SUMS,
            _SUMS,
        ),
        (
            "    where not any(o.age == users.age and o.score == 0.0 for o in users)\n",
            "    order by users.age\n",
            "`.`score` = 0.0",
            "(`_pietto_value_1`.`score` >= 0.0) AND (`_pietto_value_1`.`score` <= 0.0)",
        ),
        # An Int column, which MySQL converts.
        (
            "    where score == age\n",
            "    order by users.age\n",
            f"`score` = {_AGE}",
            f"((`score` >= {_AGE}) AND (`score` <= {_AGE})) AND ((`score` + 0.0) = CAST((`age` + 0.0) AS DOUBLE))",
        ),
        # Any other value that reads a row.
        (
            "    where score == abs(score)\n",
            "    order by users.age\n",
            "`score` = ABS(`score`)",
            "(`score` + 0.0) = (ABS(`score`) + 0.0)",
        ),
    ],
)
def test_a_float_equality_of_rows_compares_values_where_an_index_is_read_in_order(
    tmp_path: Path, body: str, tail: str, plain: str, written: str
) -> None:
    """Where MySQL reads one row of a table first, it looks the other column up by its
    value, and for an ORDER BY by the bits of its zero."""
    found = []
    for end in ("", tail):
        source = f"{SCORED}query result:\n    from users\n{body}    select r = users.age\n{end}"
        run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")
        assert run.code == 0, run.json
        found.append(" ".join(run.json["artifacts"][-1]["sql"].split()))
    bare, ordered = found
    assert plain in bare and " >= " not in bare
    assert (" + 0.0" in bare) == (plain == written)
    assert written in ordered and (plain == written or plain not in ordered)


def test_a_qualify_and_a_relation_below_test_a_float_for_zero_as_their_reader_does(
    tmp_path: Path,
) -> None:
    """The statement counts: MySQL merges the relations that it reads in order. It stores
    the rows that the QUALIFY tests, which compares a sum in both."""
    source = (
        SCORED
        + "table zeros:\n    from users\n    where score == 0.0\n    select:\n        age\n"
        "        held = score\n        n = row_number() window(order by age)\n"
        "    qualify score == 0.0 and n == 1\n"
        "query result:\n    from zeros\n    select high = {}\n"
    )
    for item, bounds in (("count()", 0), ("max(age)", 1)):
        run = cli_public.emit_sql(
            tmp_path, source.format(item), "mysql", "--format", "json"
        )
        assert run.code == 0, run.json
        sql = run.json["artifacts"][-1]["sql"]
        assert (sql.count(">= 0.0"), sql.count("= 0.0")) == (bounds, 2 + bounds)
        assert sql.count(" + 0.0) = 0.0") == 1


@pytest.mark.parametrize(
    ("key", "having", "ranged"),
    [
        ("age", "n > 1", False),
        ("age", "x > 1", True),
        ("coalesce(age, 0)", "n > 1", True),
    ],
)
def test_a_group_key_that_mysql_reads_by_min_counts_as_a_min(
    tmp_path: Path, key: str, having: str, ranged: bool
) -> None:
    source = (
        SCORED
        + f"query result:\n    from users\n    let x = {key}\n    where score == 0.0\n"
        f"    group by:\n        x\n    select:\n        x\n        n = count()\n    having {having}\n"
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    assert (">= 0.0" in run.json["artifacts"][-1]["sql"]) == ranged


@pytest.mark.parametrize("place", ("where", "inner join t on t.age == users.age and"))
@pytest.mark.parametrize(
    ("condition", "limited"),
    [
        ('m.email != "z"', False),
        ("trim(m.email) is not None", False),
        ('m.email == "a" or m.age > 1', False),
        ('upper("a") == m.email', False),
        ('lower(m.email) != "z"', False),
        ("upper(m.email) is not None", False),
        ('trim(upper(m.email)) != "z"', False),
        ('lpad(m.email, 1, "x") != "z"', True),
        ('coalesce(m.email, m.label) != "z"', True),
        ('nullif(m.email, "a") != "z"', True),
        ('(m.email if users.age > 1 else m.label) != "z"', True),
        ("round(m.score) < 9.0", True),
        ("m.age / 2 < 9", False),
        # What Pietto makes fail in them stands outside every CASE.
        ("m.age / users.age < 9", False),
        ("m.age % users.age < 9", False),
        ("m.score / 2.0 < 9.0", False),
        ("m.score * 2.0 < 9.0", False),
        ('m.email == "a" or upper(m.label) == "b"', False),
    ],
)
def test_mysql_joins_as_inner_only_by_a_condition_without_a_choice(
    tmp_path: Path, place: str, condition: str, limited: bool
) -> None:
    """MySQL makes an outer JOIN an inner one where a condition is NULL without the row,
    but not where only a CASE, COALESCE or NULLIF makes it NULL. The outer JOIN that
    stays misreads a constant of its row in an `any`, unless its relation keeps apart."""
    third = "" if place == "where" else "    let t = users\n"
    source = (
        SOURCE
        + MARKED
        + "query result:\n"
        + MARKS
        + f"{third}    {place} ({condition})\n"
        + "    select:\n        old = any(u.age == m.one for u in users)\n"
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    assert (EVERY_ROW in run.json["artifacts"][-1]["sql"]) == limited


@pytest.mark.parametrize("place", ("where", "inner join t on t.age == users.age and"))
@pytest.mark.parametrize(
    ("condition", "sql"),
    [
        (
            "m.code == users.age",
            "{m}.`code` = {u}.`age` AND (({m}.`code` = {u}.`age`) + 0)",
        ),
        ("m.code < users.age", "{m}.`code` < {u}.`age`"),
        ("m.code != 3", "{m}.`code` <> 3"),
        ("m.code != users.age", "(({m}.`code` <> {u}.`age`) + 0)"),
        ("not (m.code == 1.5)", "NOT ({m}.`code` = 1.5 AND (({m}.`code` = 1.5) + 0))"),
        (
            "m.code == 1.5 or m.age > 1",
            "({m}.`code` = 1.5 AND (({m}.`code` = 1.5) + 0)) OR ({m}.`age` > 1)",
        ),
        (
            "1.5 <= m.code <= 1.5",
            "{m}.`code` BETWEEN 1.5 AND 1.5 AND (({m}.`code` BETWEEN 1.5 AND 1.5) + 0)",
        ),
    ],
)
def test_mysql_joins_as_inner_by_a_test_of_an_any_field(
    tmp_path: Path, place: str, condition: str, sql: str
) -> None:
    """The second test of an `Any` field is a sum beside an outer JOIN: a COALESCE hides from
    MySQL that it is NULL without the row."""
    third = "" if place == "where" else "    let t = users\n"
    source = (
        SOURCE.replace("    age: Int\n", "    age: Int\n    code: Any | None\n")
        + f"{MARKED}        code\nquery result:\n{MARKS}{third}    {place} ({condition})\n"
        + "    select:\n        old = any(u.age == m.one for u in users)\n"
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    text = run.json["artifacts"][-1]["sql"]
    assert sql.format(m="`m`", u="`users`") in text
    assert EVERY_ROW not in text


@pytest.mark.parametrize("place", ("where", "inner join t on t.age == users.age and"))
@pytest.mark.parametrize("computed", (False, True))
@pytest.mark.parametrize(
    ("value", "limited"),
    [
        ("{0} * {0}", False),
        ("{0} * {0} * {0} + 1", False),
        ("round({0} * {0}, 1)", False),
        ("coalesce({0} * {0}, {0})", True),
        ("nullif({0} * {0}, 0)", True),
        ("({0} * {0} if {0} > 1 else {0})", True),
    ],
)
def test_mysql_joins_as_inner_by_a_checked_decimal(
    tmp_path: Path, place: str, computed: bool, value: str, limited: bool
) -> None:
    """The JSON_VALUE that fails past 38 digits shows MySQL the NULL of its operand, in the
    condition as in the column of the relation: it is no choice."""
    column = value.format("amount") if computed else "amount"
    tested = "m.wide" if computed else value.format("m.wide")
    third = "" if place == "where" else "    let t = users\n"
    source = (
        SOURCE.replace("    age: Int\n", "    age: Int\n    amount: Decimal(20, 2)\n")
        + f"{MARKED}        wide = {column}\nquery result:\n{MARKS}{third}    {place} {tested} < 9\n"
        + "    select:\n        old = any(u.age == m.one for u in users)\n"
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    assert "JSON_VALUE(CAST(" in sql
    assert (EVERY_ROW in sql) == limited


@pytest.mark.parametrize("again", (False, True))
@pytest.mark.parametrize(
    ("column", "condition", "limited"),
    [
        *(
            (column, condition, limited)
            for condition in ('m.x != "z"', "m.x is not None", 'trim(m.x) < "b"')
            for column, limited in (
                ("marked.email", False),
                ("trim(marked.email)", False),
                ("marked.low", False),
                ("trim(upper(marked.email))", False),
                ("coalesce(marked.email, marked.email)", True),
                ('nullif(marked.email, "a")', True),
                ('lpad(marked.email, 3, "x")', True),
                ("concat(marked.low, marked.label)", False),
                ("concat(marked.low, users.email)", False),
                ("concat(marked.low, upper(users.email))", False),
            )
        ),
        ("marked.email", 'm.x != "z" or m.x == "a"', False),
        ("marked.email", 'm.x != "z" or m.y != "z"', True),
        ("marked.email", "m.x != m.y", False),
        ('marked.email != "z" or marked.age > 1', "m.x", False),
        ('marked.email != "z" or users.age > 1', "m.x", True),
        ("lower(marked.email) == users.email", "m.x", False),
    ],
)
def test_mysql_joins_as_inner_only_by_a_column_that_one_table_makes_none(
    tmp_path: Path, column: str, condition: str, limited: bool, again: bool
) -> None:
    """A condition on a computed column of the relation, read at once or through another
    relation, rejects the left-out row for MySQL as the column's own SQL would, and only
    where the row of one table, without a choice, makes the condition NULL."""
    source = (
        SOURCE
        + MARKED
        + "table read:\n    from marked\n    inner join users on users.age == marked.age\n"
        + "    select:\n        email = marked.email\n        one = marked.one\n"
        + f"        x = {column}\n        y = users.email\n"
        + "table again:\n    from read\n    select:\n        email\n        one\n        x\n        y\n"
        + "query result:\n"
        + MARKS.replace("marked", "again" if again else "read")
        + f"    where {condition}\n"
        + "    select:\n        old = any(u.age == m.one for u in users)\n"
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    assert (EVERY_ROW in run.json["artifacts"][-1]["sql"]) == limited


@pytest.mark.parametrize(
    ("column", "limited"),
    [
        ("m.email", False),
        ("m.low", False),
        ("lower(m.email)", False),
        ("concat(m.low, m.label)", False),
        ("concat(m.low, users.email)", False),
        ('coalesce(m.low, "a")', True),
    ],
)
def test_mysql_joins_as_inner_below_only_by_the_row_left_out(
    tmp_path: Path, column: str, limited: bool
) -> None:
    """A reader's condition rejects the left-out row of an outer JOIN below only where a
    table of that row, and not one beside it, makes the column NULL without a choice."""
    source = (
        SOURCE
        + MARKED
        + "table read:\n"
        + MARKS
        + f"    select:\n        age = users.age\n        one = m.one\n        x = {column}\n"
        + 'query result:\n    from read\n    where x != "z"\n'
        + "    select:\n        old = any(u.age == read.one for u in users)\n"
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    assert (EVERY_ROW in run.json["artifacts"][-1]["sql"]) == limited


@pytest.mark.parametrize("form", ("inline", "chained", "named"))
def test_one_select_has_at_most_the_windows_that_mysql_takes(
    tmp_path: Path, form: str
) -> None:
    def emit(count: int) -> cli_public.Run:
        names = range(1, count)
        if form == "inline":
            lets, uses = "", ["window(order by age)"] * count
        elif form == "chained":
            lets = "    let w0 = window(order by age)\n" + "".join(
                f"    let w{n} = window w{n - 1}\n" for n in names
            )
            uses = [f"window w{count - 1}"]
        else:
            # Each key is a CAST, whose AS is no window.
            lets = "".join(
                f"    let w{n} = window(order by Float(age))\n" for n in range(count)
            )
            uses = [f"window w{n}" for n in range(count)]
        items = "".join(
            f"        r{n} = row_number() {use}\n" for n, use in enumerate(uses)
        )
        return cli_public.emit_sql(
            tmp_path,
            f"{SOURCE}table ranked:\n    from users\n{lets}    select:\n{items}",
            "mysql",
            "--format",
            "json",
        )

    assert emit(127).code == 0
    run = emit(128)
    assert (run.code, run.codes, run.json["artifacts"]) == (1, ["PIE-B1000"], [])
    assert (
        "more than 127 windows in one SELECT" in run.json["diagnostics"][0]["message"]
    )


FLOATS = """shape Point:
    id: Int
    x: Float
    y: Float | None
    cost: Decimal(12, 2)
source a: Point = mysql.table("a")
source b: Point = mysql.table("b")
table peaks:
    from b
    group by:
        id
    select:
        id
        top = max(y)
table high:
    from peaks
    where top > 1.0
    select:
        id
        top
query result:
"""


@pytest.mark.parametrize(
    ("body", "compared"),
    [
        # Rows of source tables: MySQL compares the columns, and can use an index.
        ("    where x == y\n    select id\n", "WHERE `x` = `y`"),
        (
            "    let o = b\n    inner join o on o.y == a.x\n    select a.id\n",
            "ON `o`.`y` = `a`.`x`",
        ),
        ("    where any(o.y < a.x for o in b)\n    select id\n", ".`y` < `a`.`x`"),
        # An `any`, and the rows of a relation that MySQL stores, also through one it merges.
        (
            "    where any(o.y == a.x for o in b)\n    select id\n",
            ".`y` + 0.0) = (`a`.`x` + 0.0)",
        ),
        (
            "    let o = peaks\n    left join o on o.top == a.x\n    select a.id\n",
            "(`o`.`top` + 0.0) = (`a`.`x` + 0.0)",
        ),
        (
            "    let o = high\n    inner join o on o.id == a.id\n"
            "    where not same_value(o.top, a.x)\n    select a.id\n",
            "(`o`.`top` + 0.0) <=> (`a`.`x` + 0.0)",
        ),
        (
            "    let o = high\n    inner join o on o.id == a.id\n"
            "    select r = o.top in (a.x, 0.5)\n",
            "(`o`.`top` + 0.0) IN ((`a`.`x` + 0.0), 0.5)",
        ),
        # The derived table that holds the inputs before a RIGHT JOIN ends in a LIMIT.
        (
            "    let o = b\n    let p = b\n    let r = b\n    left join o on o.id == a.id\n"
            "    inner join p on p.id == a.id\n    right join r on r.x == a.x\n    select r.id\n",
            "ON (`r`.`x` + 0.0) = (`__pietto_chain`.`__pietto_chain_0` + 0.0)",
        ),
        # An Int column, which MySQL converts to the Float.
        (
            "    let o = high\n    inner join o on o.id == a.id\n"
            "    where o.top != a.id\n    select a.id\n",
            "(`o`.`top` + 0.0) <> CAST(`a`.`id` AS DOUBLE)",
        ),
        # The row outside an `any` beside a DOUBLE, which can be -0.0 itself. MySQL reads a
        # literal as a DECIMAL and looks no DOUBLE up by one.
        (
            "    where any(o.id == a.id and a.x == -Float(0) for o in b)\n    select id\n",
            "(`a`.`x` + 0.0) = ((-(CAST(0 AS DOUBLE))) + 0.0)",
        ),
        (
            "    where not any(o.id == a.id and Float(0) <= a.x <= Float(0) for o in b)\n"
            "    let p = b\n    inner join p on p.id == a.id\n    select a.id\n",
            "(`a`.`x` + 0.0) BETWEEN ((CAST(0 AS DOUBLE)) + 0.0) AND "
            "((CAST(0 AS DOUBLE)) + 0.0)",
        ),
        (
            "    where any(o.id == a.id and a.x == 0.0 for o in b)\n    select id\n",
            "`a`.`x` = 0.0",
        ),
        # A number of an exponent is a DOUBLE, but as a literal alone it is no zero.
        (
            "    where any(o.y == a.id * -0.00001 for o in b)\n    select id\n",
            "`y` + 0.0) = ((`a`.`id` * (-1e-05)) + 0.0)",
        ),
        (
            "    where any(o.id == a.id and a.x == 0.00001 for o in b)\n    select id\n",
            "`a`.`x` = 1e-05",
        ),
        # An `any` before a JOIN is one too, and keeps a DECIMAL that it computes as a DOUBLE.
        *(
            (
                f"    where {test}(o.id * 0.5 == a.x for o in b)\n    let p = b\n"
                "    inner join p on p.id == a.id\n    select a.id\n",
                "CAST((`_pietto_any_1`.`id` * 0.5) AS DOUBLE) = (`a`.`x` + 0.0)",
            )
            for test in ("any", "not any")
        ),
        # So an Int and a Decimal of that row, but not those of the row that it tests.
        (
            "    where any(o.y == 0.5 and a.id == -Float(0) for o in b)\n    select id\n",
            "CAST(`a`.`id` AS DOUBLE) = ((-(CAST(0 AS DOUBLE))) + 0.0)",
        ),
        (
            "    where not any(o.id == a.id and same_value(a.cost, -Float(0)) for o in b)\n"
            "    let p = b\n    inner join p on p.id == a.id\n    select a.id\n",
            "CAST(`a`.`cost` AS DOUBLE) <=> ((-(CAST(0 AS DOUBLE))) + 0.0)",
        ),
        (
            "    where any(o.id == a.id and Float(0) <= a.cost <= Float(0) for o in b)\n"
            "    select id\n",
            "CAST(`a`.`cost` AS DOUBLE) BETWEEN ((CAST(0 AS DOUBLE)) + 0.0) AND "
            "((CAST(0 AS DOUBLE)) + 0.0)",
        ),
        (
            "    where any(o.id == a.id and o.cost == -Float(0) for o in b)\n    select id\n",
            ".`cost` AS DOUBLE) = (-(CAST(0 AS DOUBLE)))",
        ),
        (
            "    from high\n    where any(o.id == high.id and high.top == 0.5 for o in b)\n"
            "    select id\n",
            "(`high`.`top` + 0.0) = 0.5",
        ),
        (
            "    from high\n    where any(high.top <= 0.5 <= high.top for o in b)\n"
            "    select id\n",
            "0.5 BETWEEN (`high`.`top` + 0.0) AND (`high`.`top` + 0.0)",
        ),
        # A constant, also as both bounds of a range, but not for the rows of a source table.
        ("    where any(o.y == 0.5 for o in b)\n    select id\n", ".`y` = 0.5"),
        (
            "    where any(o.id == a.id and o.y == Float(0) for o in b)\n    select id\n",
            ".`y` = (CAST(0 AS DOUBLE))",
        ),
        ("    from high\n    where top == 0.5\n    select id\n", "(`top` + 0.0) = 0.5"),
        (
            "    from high\n    where top == -Float(0)\n    select id\n",
            "(`top` + 0.0) = ((-(CAST(0 AS DOUBLE))) + 0.0)",
        ),
        (
            "    where any(0.5 <= o.top <= 0.5 for o in high)\n    select id\n",
            ".`top` + 0.0) BETWEEN 0.5 AND 0.5",
        ),
        (
            "    select:\n        id\n"
            "        f = first_value(x) window(partition by id order by y)\n"
            "    qualify f == 0.5\n",
            "(`f` + 0.0) = 0.5",
        ),
    ],
)
def test_two_floats_compare_as_sums_with_zero_where_mysql_may_store_one(
    tmp_path: Path, body: str, compared: str
) -> None:
    """MySQL finds a Float in a temporary table in MEMORY by its bits, so -0.0 and 0.0
    are apart there; `x + 0.0` is 0.0 for both. Elsewhere it compares the columns."""
    body = body if body.startswith("    from") else "    from a\n" + body
    run = cli_public.emit_sql(tmp_path, FLOATS + body, "mysql", "--format", "json")

    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    assert compared in sql
    assert sql.count(" + 0.0") == compared.count(" + 0.0")


EVENTS = (
    "shape Event:\n    id: Int\n    a: Int\n    b: Int | None\n    c: Int | None\n"
    "    d: Decimal(12, 2)\n    x: Float\n    day: Date\n    at: Timestamp\n    name: Text\n"
    'source events: Event = mysql.table("app.events")\n'
    'source others: Event = mysql.table("app.others")\n'
)


@pytest.mark.parametrize(
    ("condition", "column", "coalesced"),
    [
        # A comparison by itself, which MySQL makes a range of.
        ("b <= 5 and a > 1", "b", False),
        ("not (b == 5) and b is not None", "b", False),
        ("b is None", "b", False),
        ("b in (3, 5) or b > 7 or b < -7", "b", False),
        ("not (b > 5 or a == 1)", "b", False),
        ("same_value(b, 5)", "b", False),
        ("2 <= +b <= 5", "b", False),
        ("d == -1.25 or d > 2.5", "d", False),
        ('"1950-01-31" <= day <= "2050-01-31"', "day", False),
        ('"2026-01-31 10:00:00" <= at <= "9999-12-31 00:00:00"', "at", False),
        # One that another operation reads.
        ("coalesce(b <= 5, False)", "b", True),
        ("(b <= 5) == True", "b", True),
        ("(b is None) == (a == 1)", "b", True),
        ("nullif(b in (3, 5), False)", "b", True),
        ("(2 <= b <= 5 if a == 1 else False)", "b", True),
        ("b <= 5 and coalesce(b != 3, True)", "b", True),
        ("coalesce(same_value(b, c), False)", "b", True),
        ("b == c", "b", True),
        # In an OR beside another column, or beside NULL.
        ("b <= 5 or a == 1", "b", True),
        ("a > 0 and (b <= 5 or c == 1)", "b", True),
        ("not (b <= 5 and a == 1)", "b", True),
        ("b is None or b <= 5", "b", True),
        ("not (b is not None and b > 5)", "b", True),
        ("not same_value(b, 5)", "b", True),
        # Of a constant that the type may not hold.
        ("-1 <= b <= 5", "b", True),
        ("b == 5.5 or b > 7", "b", True),
        ('"1950-01-31 00:00:00" <= at <= "2026-01-31 00:00:00"', "at", True),
        ('at == "2026-01-31 10:00:00.5" or at < "2026-01-01 00:00:00"', "at", True),
        # In a chain so long that MySQL can give its ranges up, but not in a list.
        pytest.param(
            " and ".join(f"b != {k}" for k in range(31)), "b", False, id="a chain"
        ),
        pytest.param(
            " and ".join(f"b != {k}" for k in range(32)), "b", True, id="a long chain"
        ),
        pytest.param(
            f"b not in ({', '.join(map(str, range(5000)))})",
            "b",
            False,
            id="a long list",
        ),
        # Of another column, or under an operation that hides the column.
        ("coalesce(c <= 5, False)", "b", True),
        ("coalesce(b + 1 <= 5, False)", "b", True),
        ("abs(b) <= 5 or a == 1", "b", True),
        ("coalesce(b, 0) <= 5", "b", True),
        ("any(o.b == events.b for o in others) or a == 1", "b", True),
        # A list or an OR gives a column more than one value, each with a key of its own.
        ("c in (1, 2) and a > 1", "b", False),
        ("(c == 1 or c == 2) and d == 7", "b", False),
        ("c not in (1, 2) and c != 3", "b", False),
        ("c in (1, 2) and (c == 1 or a == 1)", "b", True),
        ("(c == 1 or c == 2) and c != 2", "b", True),
        ("c in (1, 2) and c in (2, 3)", "b", True),
        ("a in (1, 2) and a > 1", "b", True),
        ("c in (1, 2) and c >= a", "b", True),
        ("c in (1, 2) and c % 2 == 1", "b", True),
        ("not (c not in (1, 2)) and c >= 2", "b", True),
        # Of a text that a CHAR(1) column holds, or does not.
        ('name in ("y", "n")', "b", False),
        ('name == "yes"', "b", False),
        ('"abc" <= name <= "abd"', "b", False),
        ('name in ("yes", "n")', "b", True),
        ('name == "y" or name == " "', "b", True),
        # Of a number that a FLOAT column holds, or does not.
        ("x == 25.1", "x", False),
        ("x == -25.5 or x < -30", "x", False),
        ("x == 25.1 or x < 10.0", "x", True),
        ("x in (-0.1, 7.0)", "b", True),
        ("x in (16777216.0, 7.0)", "b", False),
        ("x in (16777217.0, 7.0)", "b", True),
    ],
)
def test_mysql_reads_a_group_from_the_rows_where_an_index_can_lose_it(
    tmp_path: Path, condition: str, column: str, coalesced: bool
) -> None:
    """MySQL 8.4 reads one key of each group from an index for MIN and MAX, for DISTINCT
    and for COUNT(DISTINCT), and loses the group where a test that is no range of its own
    fails on that key. It reads the rows for the aggregate of COALESCE(column), and for a
    GROUP BY that counts them."""
    query = (
        f"query result:\n    from events\n    where {condition}\n    group by a\n"
        f"    select:\n        a\n        low = min({column})\n        high = max({column})\n"
        f"        last = max(id)\n    having high >= low\n"
    )
    relation = (
        f"table kept:\n    from events\n    where {condition}\n    select:\n        id\n"
        f"        a\n        w = {column}\ntable named:\n    from kept\n    select:\n"
        f"        a\n        v = {'+' * (column in 'bd')}w\nquery result:\n    from named\n    group by a\n"
        "    select:\n        a\n        low = min(v)\n"
    )
    for text, extremes, name in ((query, 4, column), (relation, 1, "v")):
        run = cli_public.emit_sql(tmp_path, EVENTS + text, "mysql", "--format", "json")
        assert run.code == 0, run.json
        sql = run.json["artifacts"][-1]["sql"]
        assert sql.count(f"(COALESCE(`{name}`))") == extremes * coalesced
        assert len(re.findall(rf"M(?:IN|AX)\(`{name}`\)", sql)) == (
            extremes * (not coalesced)
        )
        assert ("MAX(COALESCE(`id`))" in sql) == (coalesced and text == query)

    text = (
        f"table kept:\n    from events\n    where {condition}\n    select distinct a, day\n"
        f"query result:\n    from events\n    where {condition}\n"
        "    select:\n        n = count_distinct(a)\n        m = count_distinct(a, day)\n"
    )
    run = cli_public.emit_sql(tmp_path, EVENTS + text, "mysql", "--format", "json")
    assert run.code == 0, run.json
    distinct, counted = (
        " ".join(item["sql"].split()) for item in run.json["artifacts"]
    )
    grouped = "GROUP BY `a`, `day` HAVING COUNT(*) > 0"
    assert (grouped in distinct, "DISTINCT" in distinct) == (coalesced, not coalesced)
    assert ("COUNT(DISTINCT COALESCE(`a`))" in counted) == coalesced
    assert ("COUNT(DISTINCT COALESCE(`a`), `day`)" in counted) == coalesced


@pytest.mark.parametrize(
    ("condition", "coalesced"),
    [
        ("c in (1, 2) and b <= 5", ["b"]),
        ("(c == 1 or c == 2) and b is not None and id > 3", ["b", "id"]),
        ("a in (1, 2) and id > 3", []),
        ("c in (1, 2) and a > 3", []),
        ("b in (1, 2) and a > 3", []),
        ("c == 1 and b <= 5 and id > 3", []),
    ],
)
def test_mysql_reads_an_extreme_from_the_rows_beside_a_list_and_a_condition_on_it(
    tmp_path: Path, condition: str, coalesced: list[str]
) -> None:
    """MySQL takes the group's columns from the last key that it reads. Where a list gives a column
    between the group's and that of a MIN or MAX several values, and no row of the last one is in the
    range of the latter, that is a key of the next group. DISTINCT and COUNT(DISTINCT) read no
    range."""
    text = "".join(
        f"query top_{column}:\n    from events\n    where {condition}\n    group by a\n"
        f"    select:\n        a\n        top = max({column})\n"
        for column in ("b", "id")
    )
    text += (
        f"table kept:\n    from events\n    where {condition}\n    select distinct a\n"
        f"query counted:\n    from events\n    where {condition}\n"
        "    select:\n        n = count_distinct(a)\n"
    )
    run = cli_public.emit_sql(tmp_path, EVENTS + text, "mysql", "--format", "json")
    assert run.code == 0, run.json
    *tops, distinct, counted = (item["sql"] for item in run.json["artifacts"])
    for column, sql in zip(("b", "id"), tops, strict=True):
        assert (f"MAX(COALESCE(`{column}`))" in sql) == (column in coalesced)
        assert (f"MAX(`{column}`)" in sql) == (column not in coalesced)
    assert " DISTINCT\n" in distinct
    assert "COUNT(DISTINCT `a`)" in counted


@pytest.mark.parametrize(
    ("relation", "coalesced"),
    [
        pytest.param(
            "    select:\n        a\n        b\n        f = b <= 5\n", True, id="a flag"
        ),
        pytest.param(
            "    select:\n        a\n        b\n        f = b <= 5\n    limit 9\n",
            False,
            id="a stored flag",
        ),
        pytest.param(
            "    group by a, b\n    select:\n        a\n        b\n        c = max(c)\n"
            "table flags:\n    from grouped\n    select:\n        a\n        b\n"
            "        f = c <= 5\n",
            False,
            id="a grouped flag",
        ),
        pytest.param(
            "    left join others on others.id == events.a\n    select:\n"
            "        a = events.a\n        b = events.b\n        f = events.b <= 5\n",
            False,
            id="a joined flag",
        ),
    ],
)
def test_mysql_reads_a_grouped_extreme_from_the_rows_of_a_merged_flag(
    tmp_path: Path, relation: str, coalesced: bool
) -> None:
    """A comparison that a relation computes counts as one inside another operation where
    MySQL merges the relation. MySQL reads no key of a group of stored or joined rows."""
    first = "grouped" if "table flags" in relation else "flags"
    source = (
        f"{EVENTS}table {first}:\n    from events\n{relation}query result:\n    from flags\n"
        "    where f\n    group by a\n    select:\n        a\n        high = max(b)\n"
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    assert ("MAX(COALESCE(`b`))" in sql) == coalesced
    assert ("MAX(`b`)" in sql) != coalesced


@pytest.mark.parametrize(
    ("kept", "column", "reads", "copies"),
    [
        pytest.param(
            "    select:\n        age\n    limit 3\n", "age", 2, None, id="tied limit"
        ),
        pytest.param(
            "    select:\n        age\n        r = rank() window(order by age)\n",
            "age",
            2,
            2,
            id="window",
        ),
        pytest.param(
            "    group by:\n        age\n    select:\n        age\n        n = count()\n",
            "age",
            2,
            2,
            id="group",
        ),
        pytest.param(
            "    group by:\n        age\n    select:\n        age\n        n = count()\n",
            "age",
            3,
            None,
            id="three reads",
        ),
        pytest.param("    select:\n        n = count()\n", "n", 2, 0, id="one row"),
        pytest.param("    select:\n        age\n", "age", 2, 0, id="merged"),
    ],
)
def test_mysql_copies_a_relation_that_a_full_join_reads_twice(
    tmp_path: Path, kept: str, column: str, reads: int, copies: int | None
) -> None:
    """Both arms of MySQL's FULL JOIN read the CTE of the other relation. MySQL keeps a
    CTE that it cannot merge in one temporary table for the statement and loses rows
    of the second read once that table leaves memory, so each arm reads a copy of its
    SQL, which MySQL computes apart; a third read, or two of a CTE that picks among tied
    rows, is refused. A CTE of one row or one that MySQL merges is read by name."""
    third = (
        "    let j = kept\n    left join j on j.age == users.age\n"
        if reads == 3
        else ""
    )
    source = (
        f"{SOURCE}table kept:\n    from users\n{kept}query result:\n    from users\n"
        f"    let k = kept\n    full join k on k.{column} == users.age\n{third}"
        f"    select:\n        a = users.age\n        b = k.{column}\n"
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    messages = [item["message"] for item in run.json["diagnostics"]]
    expected = (
        "MySQL SQL emission is not implemented for RelationIR: result. Its SQL reads "
        "relation kept more than once, and MySQL keeps that relation in one temporary "
        "table for the whole statement: MySQL 8.4.12 loses rows of a second read once "
        "that table leaves memory, and 8.4.13 can still fail with error 1146, or lose "
        "rows of an INTERSECT or EXCEPT. "
    )
    assert any(message.startswith(expected) for message in messages) == (copies is None)
    assert run.code == (1 if copies is None else 0), run.json
    if copies is not None:
        sql = run.json["artifacts"][-1]["sql"]
        body = sql.split("`kept` AS (\n", 1)[1].split("\n)", 1)[0]
        # The definition stays, read nowhere; each copy is its SQL, which ends in a LIMIT.
        limited = body if "LIMIT" in body else f"{body}\nLIMIT 18446744073709551615"
        assert sql.count(f"(\n{limited}\n)") == copies + (limited == body)
        assert sql.count(f"(\n{body}\n)") == 1 + (copies if limited == body else 0)
        assert ("FROM `kept`" in sql or "JOIN `kept`" in sql) == (copies == 0)


def test_mysql_counts_reads_that_double_at_each_relation(tmp_path: Path) -> None:
    """Each table reads the one before it twice, so the reads of the first pass any
    integer, where a build with overflow checks ended in a panic."""
    tables = "".join(
        f"table s{i}:\n    from s{i - 1}\n    let other = s{i - 1}\n"
        "    cross join other\n    select age = other.age\n"
        for i in range(1, 66)
    )
    source = (
        f"{SOURCE}table s0:\n    from users\n    select age\n{tables}"
        "query result:\n    from s65\n    select age\n"
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 1
    message = run.json["diagnostics"][0]["message"]
    assert "makes more than 30000 SELECTs of its SQL" in message


@pytest.mark.parametrize(
    ("join", "reads", "copies"),
    [
        pytest.param("full", 2, 2, id="full join"),
        pytest.param("full", 3, None, id="full join, three reads"),
        pytest.param("inner", 2, 0, id="inner join, merged"),
    ],
)
def test_mysql_keeps_a_relation_whose_any_reads_a_constant_through_a_full_join(
    tmp_path: Path, join: str, reads: int, copies: int | None
) -> None:
    """MySQL reads a field that the derived table of a FULL JOIN holds as a column of
    that table, also a constant such as `one = 1` of the relation that it reads, so it
    keeps a relation whose `any` reads one in a temporary table: a statement reads it
    through a copy for each of two reads and is refused a third. Through another JOIN
    the field stays a constant, and MySQL merges the relation, which is read by name."""
    third = (
        "    let j = flagged\n    left join j on j.age == users.age\n"
        if reads == 3
        else ""
    )
    source = (
        f"{SOURCE}table ones:\n    from users\n    select:\n        age\n        one = 1\n"
        "table flagged:\n    from users\n    let o = ones\n"
        f"    {join} join o on users.age == o.age\n"
        "    select:\n        age = users.age\n"
        "        seen = any(o.one == u.age for u in users)\n"
        "query result:\n    from users\n    let f = flagged\n"
        f"    full join f on f.age == users.age\n{third}"
        "    select:\n        a = users.age\n        b = f.age\n"
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    messages = [item["message"] for item in run.json["diagnostics"]]
    expected = (
        "MySQL SQL emission is not implemented for RelationIR: result. Its SQL reads "
        "relation flagged more than once"
    )
    assert any(message.startswith(expected) for message in messages) == (copies is None)
    assert run.code == (1 if copies is None else 0), run.json
    if copies is not None:
        sql = run.json["artifacts"][-1]["sql"]
        body = sql.split("`flagged` AS (\n", 1)[1].split("\n)\nSELECT /*+", 1)[0]
        assert ("`__pietto_full`.`__pietto_full_1` = " in body) == (join == "full")
        assert sql.count(f"(\n{body}\nLIMIT 18446744073709551615\n)") == copies
        assert ("JOIN `flagged`" in sql) == (copies == 0)


ROWS = (
    "shape Row:\n    id: Int\n    a: Int | None\n    b: Int | None\n    x: Float\n"
    "    k: Text\n    d: Date\n    p: Bool\n    c: Decimal(12, 2)\n"
    'source rows: Row = mysql.table("app.rows")\n'
)
READER = "table q:\n    from g\n    where v > 5\n    select id\n"


def _read(directory: Path, relations: str) -> str:
    run = cli_public.emit_sql(directory, ROWS + relations, "mysql", "--format", "json")
    assert run.code == 0, run.json
    (sql,) = (item["sql"] for item in run.json["artifacts"] if item["name"] == "q")
    return sql


def _guard(sql: str) -> str:
    """The guard around the output `v` of `g`: its tests and its values."""
    form = r"^    (?:CASE WHEN (.*) ELSE NULL END|IF\((.*)\)) AS `v`"
    ((case, choice),) = re.findall(form, sql, re.MULTILINE)
    return case or choice


@pytest.mark.parametrize(
    ("value", "fails"),
    [("a / b", True), ("a % b", True), ("x / x", True), ("x * x", True)]
    + [("coalesce(a / b, 0)", True), ("a / b + a", True)]
    + [('len(lpad(k, b, "0"))', True), ("year(add_months(d, b))", True)]
    + [("a / 3", False), ("a % 3", False), ("coalesce(a, b)", False)]
    + [('len(lpad(k, 9, "0"))', False), ("len(upper(k))", False)]
    # MySQL alone fails these.
    + [("a + b", False), ("a - b", False), ("a * b", False), ("x + x", False)]
    + [("-a", False), ("abs(a)", False), ("a / -1", False)],
)
def test_mysql_computes_a_tested_value_only_for_the_rows_of_its_relation(
    tmp_path: Path, value: str, fails: bool
) -> None:
    """MySQL merges `g` and tests `v > 5` before the WHERE of `g`."""
    relation = f"table g:\n    from rows\n    where p\n    select id, v = {value}\n"
    sql = _read(tmp_path, relation + READER)
    plain = _read(tmp_path, relation + READER.replace("where v > 5", "where id > 5"))
    assert "CASE WHEN `p` THEN" not in plain
    if fails:
        assert _guard(sql).startswith("`p` THEN ")
        assert sql.count("CASE WHEN `p` THEN") == 1
    else:
        assert sql == plain.replace("WHERE `id` > 5", "WHERE `v` > 5")


CHECKED = (
    "CASE WHEN `b` = 0 AND `a` IS NOT NULL THEN CAST(9223372036854775807 AS SIGNED)"
    " + CAST(5 AS SIGNED) ELSE `a` DIV CAST(`b` AS DECIMAL(65, 0)) END"
)
NO_ZERO = "table f:\n    from rows\n    where b != 0\n    select id, b\n"
ON_FILTER = (
    "table g:\n    from rows\n    let o = rows\n"
    "    inner join o on o.id == rows.id and o.b != 0\n"
)


@pytest.mark.parametrize(
    ("relations", "tests"),
    [
        # The filter stands in the relation of the value, in one below it, or in one above.
        (
            "table g:\n    from rows\n    where b != 0\n    select id, v = a / b\n",
            "(`b` <> 0)",
        ),
        (
            "table f:\n    from rows\n    where b != 0\n    select id, a, c = b\n"
            "table g:\n    from f\n    where a != 1\n    select id, v = a / c\n",
            "(`__pietto_kept` AND (`a` <> 1))",
        ),
        (
            "table f:\n    from rows\n    select id, b, w = a / b\n"
            "table g:\n    from f\n    where b != 0\n    select id, v = w\n",
            "(`b` <> 0)",
        ),
        # An output that tells nothing new keeps its text: the filter tests the value itself.
        (
            "table f:\n    from rows\n    where b != 0\n    select id, b, w = a / b\n"
            "table g:\n    from f\n    where w is not None and b != 3\n    select id, v = w\n",
            "(`b` <> 3)",
        ),
        # Nor does a test that can fail follow without the one before it.
        (
            "table f:\n    from rows\n    select id, a, b, w = a / b\n"
            "table f2:\n    from f\n    select id, a, b, w = w + 1\n"
            "table g:\n    from f2\n    where w > 0 and a % b > 1 and b != 3\n"
            "    select id, v = w\n",
            "(`b` <> 3)",
        ),
        # What an ON tests of one input counts, a key does not.
        (
            "table g:\n    from rows\n    let o = rows\n"
            "    inner join o on o.id == rows.id and o.b != 0\n    select rows.id, v = rows.a / o.b\n",
            "(`o`.`b` <> 0)",
        ),
        # An outer JOIN after it leaves such a row there, or leaves the row of `o` out.
        (
            f"{ON_FILTER}    let r = rows\n    left join r on r.id == o.a\n"
            "    select rows.id, v = rows.a / o.b\n",
            "(`o`.`b` <> 0)",
        ),
        (
            f"{ON_FILTER}    let r = rows\n    right join r on r.id == o.a\n"
            "    select r.id, v = r.a / o.b\n",
            "((`o`.`id` IS NULL) OR (`o`.`b` <> 0))",
        ),
        # The ON of an outer JOIN tests the input that it leaves out, and no other.
        (
            "table g:\n    from rows\n    let o = rows\n"
            "    left join o on o.id == rows.id and o.b != 0 and rows.a != 1\n"
            "    select rows.id, v = rows.a / o.b\n",
            "((`o`.`id` IS NULL) OR (`o`.`b` <> 0))",
        ),
        (
            "table g:\n    from rows\n    let o = rows\n"
            "    right join o on o.id == rows.id and rows.b != 0 and o.a != 1\n"
            "    select o.id, v = o.a / rows.b\n",
            "((`rows`.`id` IS NULL) OR (`rows`.`b` <> 0))",
        ),
        # The second JOIN tests a row that the third leaves out, as the first could.
        (
            "table g:\n    from rows\n    let r = rows\n    let o = rows\n    let s = rows\n"
            "    left join r on r.id == rows.id\n"
            "    inner join o on o.id == rows.id and r.b != 0\n"
            "    right join s on s.id == o.a\n"
            "    select s.id, v = s.a / coalesce(r.b, 1)\n",
            "((`__pietto_chain`.`__pietto_chain_1` IS NULL)"
            " OR (`__pietto_chain`.`__pietto_chain_0` <> 0))",
        ),
        # Only the ON of the FULL JOIN itself is left as it is.
        (
            "table g:\n    from rows\n    let o = rows\n    let s = rows\n"
            "    full join s on s.id == rows.id\n"
            "    inner join o on o.id == rows.id and o.b != 0\n"
            "    select rows.id, v = o.a / o.b\n",
            "(`o`.`b` <> 0)",
        ),
        (
            f"{ON_FILTER}    let s = rows\n    full join s on s.id == o.id\n"
            "    select s.id, v = s.a / coalesce(o.b, 1)\n",
            "((`__pietto_full`.`__pietto_full_3` IS NULL)"
            " OR (`__pietto_full`.`__pietto_full_2` <> 0))",
        ),
        # The JOIN can leave out a row of `f`: MySQL has NULL in `id` there, and else no NULL.
        (
            f"{NO_ZERO}table g:\n    from rows\n    let r = f\n"
            "    left join r on r.id == rows.id\n    where r.b is not None\n"
            "    select rows.id, v = rows.a / r.b\n",
            "(((`r`.`id` IS NULL) OR `r`.`__pietto_kept`) AND (`r`.`b` IS NOT NULL))",
        ),
        (
            f"{NO_ZERO}table f2:\n    from rows\n    let r = f\n"
            "    left join r on r.id == rows.id\n    select rows.id, rows.a, r.b\n"
            "table g:\n    from f2\n    select id, v = a / b\n",
            "`__pietto_kept`",
        ),
        # Where each column can be NULL, a row reads as one left out if all of them are.
        (
            "table f:\n    from rows\n    where b != 0\n    select a, b\n"
            "table g:\n    from rows\n    let r = f\n    left join r on r.a == rows.a\n"
            "    select rows.id, v = rows.a / coalesce(r.b, 0)\n",
            "(((`r`.`a` IS NULL) AND (`r`.`b` IS NULL)) OR `r`.`__pietto_kept`)",
        ),
        # MySQL goes on after a NULL and an AND, but not after a NULL test of a CASE.
        (
            "table g:\n    from rows\n    where a < 5 and a / b < 9\n    select id, v = a % b\n",
            f"(CASE WHEN (`a` < 5) THEN (({CHECKED}) < 9) ELSE NULL END)",
        ),
        # For its zero the WHERE itself fails, which NULL would hide.
        (
            "table g:\n    from rows\n    where a / b > 2\n    select id, v = a % b\n",
            f"(({CHECKED}) > 2)",
        ),
        # It fails only for a row that the filters before it keep, also in the guard of a column
        # that the relation passes on.
        (
            "table f:\n    from rows\n    where b != 0\n    select id, a, b, w = a % b\n"
            "table g:\n    from f\n    where a / b > 2\n    select id, v = w\n",
            f"(CASE WHEN `__pietto_kept` THEN (({CHECKED}) > 2) ELSE NULL END)",
        ),
        # A relation read is not written again.
        (
            "table g:\n    from rows\n    where any(o.id == rows.a for o in rows) and b != 0\n"
            "    select id, v = a / b\n",
            "(`b` <> 0)",
        ),
    ],
)
def test_mysql_tests_what_a_relation_keeps_before_its_values(
    tmp_path: Path, relations: str, tests: str
) -> None:
    """Where a JOIN can leave out a row, the guard is no CASE, which would hide that."""
    first = f"{tests} THEN (CASE WHEN "
    if re.search("(left|right|full) join", relations):
        first = f"{tests[1:-1] if tests.startswith('(') else tests}, IF("
    elif "v = w" in relations:
        first = f"{tests} THEN `w`"
    assert _guard(_read(tmp_path, relations + READER)).startswith(first)


@pytest.mark.parametrize(
    ("join", "test", "value", "guarded"),
    [
        ("left", "o.b != 0", "rows.a / o.b", True),
        ("left", "o.b != 0", "rows.a / rows.b", False),
        ("left", "rows.b != 0", "rows.a / rows.b", False),
        ("right", "rows.b != 0", "o.a / rows.b", True),
        ("right", "rows.b != 0", "o.a / o.b", False),
        ("right", "o.b != 0", "o.a / o.b", False),
    ],
)
def test_mysql_tests_what_an_outer_join_leaves_out_for_its_values(
    tmp_path: Path, join: str, test: str, value: str, guarded: bool
) -> None:
    """The JOIN shows each row of its other input, whatever its ON tests, and a value of one
    table asks nothing of the other."""
    relation = (
        f"table g:\n    from rows\n    let o = rows\n    {join} join o on o.id == rows.id"
        f" and {test}\n    select rows.id, v = {value}\n"
    )
    sql = _read(tmp_path, relation + READER)
    assert ("    IF((`" in sql and " IS NULL) OR (`" in sql) is guarded
    assert "CASE" not in sql


@pytest.mark.parametrize(
    "reader",
    [
        "    from g\n    where v * 2 > 5\n    select id\n",
        "    from rows\n    let r = g\n    inner join r on r.v == rows.a\n    select rows.id\n",
        "    from rows\n    where any(r.v == rows.a for r in g)\n    select id\n",
        "    from rows\n    select id, seen = any(r.v == rows.a for r in g)\n",
    ],
)
def test_mysql_guards_a_value_for_each_condition_that_reads_it(
    tmp_path: Path, reader: str
) -> None:
    relation = "table g:\n    from rows\n    where b != 0\n    select id, v = a / b\n"
    sql = _read(tmp_path, f"{relation}table q:\n{reader}")
    assert _guard(sql).startswith("(`b` <> 0) THEN (")


@pytest.mark.parametrize("join", ["inner", "left", "right"])
def test_mysql_guards_a_value_in_the_on_of_a_join_before_a_full_join(
    tmp_path: Path, join: str
) -> None:
    """Both halves of the FULL JOIN have the ON of the JOIN before it."""
    relations = (
        "table g:\n    from rows\n    where b != 0\n    select id, a, b\n"
        "table q:\n    from rows\n    let r = g\n    let s = rows\n"
        f"    {join} join r on r.id == rows.id and r.a / r.b > 5\n"
        "    full join s on s.id == rows.id\n    select rows.id, i = r.id, o = s.id\n"
    )
    sql = _read(tmp_path, relations)
    guard = "IF(`r`.`__pietto_kept`, IF(`r`.`b` = 0 AND `r`.`a` IS NOT NULL, "
    assert sql.count(f"AND ({guard}") == 2
    assert sql.count(", `r`.`a` * 0 + `r`.`b` * 0) > 5)") == 2


@pytest.mark.parametrize("later", ["inner", "left", "right", "full", "cross"])
@pytest.mark.parametrize("filtered", [False, True])
def test_mysql_asks_in_an_on_only_what_is_joined_before_it(
    tmp_path: Path, later: str, filtered: bool
) -> None:
    """The ON computes a value of `r`; `s`, whose rows a filter removes too, comes after it."""
    on = "" if later == "cross" else " on s.id == r.id"
    relations = (
        "table g:\n    from rows\n    where b != 0\n    select id, a, b\n"
        f"table q:\n    from rows\n    let r = {'g' if filtered else 'rows'}\n    let s = g\n"
        "    inner join r on r.id == rows.id and r.a / r.b == 2\n"
        f"    {later} join s{on}\n    select rows.id, i = r.id, o = s.id\n"
    )
    sql = _read(tmp_path, relations)
    assert "`s`.`__pietto_kept`" not in sql
    assert ("`r`.`__pietto_kept`" in sql) is filtered
    assert ("CASE" in sql) is (later in {"inner", "cross"})


@pytest.mark.parametrize("join", ["inner", "left", "right", "full", "cross"])
@pytest.mark.parametrize("above", [False, True])
def test_mysql_asks_nothing_of_a_table_that_a_value_does_not_read(
    tmp_path: Path, join: str, above: bool
) -> None:
    """MySQL tests the value of `rows` before it joins the filtered relation, not after."""
    on = "" if join == "cross" else " on r.id == rows.id"
    where = "    where a / b == 5\n" if above else "    where rows.a / rows.b == 5\n"
    joined = (
        "    from rows\n    let r = g\n"
        f"    {join} join r{on}\n    let s = rows\n    inner join s on s.id == rows.id and s.a != 3\n"
    )
    shown = "    select id = rows.id, a = rows.a, b = rows.b, i = r.id\n"
    relations = "table g:\n    from rows\n    where b != 0\n    select id, a, b\n" + (
        f"table j:\n{joined}{shown}table q:\n    from j\n{where}    select id, i\n"
        if above
        else f"table q:\n{joined}{where}{shown}"
    )
    sql = _read(tmp_path, relations)
    assert "__pietto_kept" not in sql
    assert sql.count(" DIV ") == 1


def test_mysql_tells_of_no_more_sets_of_tables_than_a_join_can_have(
    tmp_path: Path,
) -> None:
    """Relations that each join the last one to itself doubled them: sixteen took hours."""
    relations = (
        "table r0:\n    from rows\n    where b != 0\n    select id, a, v = a / b\n"
    )
    for i in range(16):
        relations += (
            f"table r{i + 1}:\n    from r{i}\n    let o = r{i}\n"
            f"    inner join o on o.id == r{i}.id\n    where r{i}.a > {i}\n"
            f"    select r{i}.id, r{i}.a, v = o.v\n"
        )
    run = cli_public.emit_sql(tmp_path, ROWS + relations, "mysql", "--format", "json")
    assert {item["code"] for item in run.json["diagnostics"]} >= {"PIE-B1000"}


def test_mysql_has_a_column_without_failures_for_a_guard_above_it(
    tmp_path: Path,
) -> None:
    """The second value of a guard fails for no row, so it reads no column that can fail."""
    source = (
        "table g:\n    from rows\n    where b != 0\n    select id, a, b\n"
        "table h:\n    from g\n    select id, a, w = a / b, __pietto_bare = k2\n"
        "table q:\n    from rows\n    let r = h\n    {} join r on r.id == rows.id\n"
        "    where r.w / r.a > 5\n    select rows.id\n"
    ).replace(", b\ntable h", ", b, k2 = k\ntable h")
    sql = _read(tmp_path, source.format("left"))
    assert "    `a` * 0 + `b` * 0 AS `__pietto_bare2`\n" in sql
    assert ", `r`.`__pietto_bare2` * 0 + `r`.`a` * 0) > 5" in sql
    assert "__pietto_bare2" not in _read(tmp_path, source.format("inner"))


BEHIND_A_LEFT_JOIN = (
    "table g:\n    from rows\n    where p\n    select id, x, v = {}\n"
    "table q:\n    from rows\n    let r = g\n    left join r on r.id == rows.id\n"
    "    where {}\n    select rows.id\n"
)


@pytest.mark.parametrize(
    ("value", "test", "other"),
    [
        ("add_months(d, b)", "> r.d", "DATE_ADD(`d`, INTERVAL `b` * 0 MONTH)"),
        (
            "year(add_months(d, a - b))",
            "> 5",
            "CAST(YEAR(DATE_ADD(`d`, INTERVAL (`a` * 0 + `b` * 0) * 0 MONTH)) AS SIGNED)",
        ),
        ('lpad(k, a - b, "0")', '!= "a"', "LEFT(`k`, (`a` * 0 + `b` * 0) * 0)"),
        # The least Int has no opposite, no absolute value and no quotient by -1.
        ("a / b", "> 5", "`a` * 0 + `b` * 0"),
        ("-a % b", "> 5", "(`a` * 0) * 0 + `b` * 0"),
        ("abs(a) / b", "> 5", "ABS(`a` * 0) * 0 + `b` * 0"),
        ("x / x / x", "> 1.0", "(`x` * 0 + `x` * 0) * 0 + `x` * 0"),
        (
            "c * c * c * c",
            "> 1.0",
            "CAST((((`c` * `c`) * `c`) * `c`) * 0 AS DECIMAL(38, 8))",
        ),
    ],
)
def test_mysql_has_no_warning_for_a_row_that_a_filter_removes(
    tmp_path: Path, value: str, test: str, other: str
) -> None:
    """`mysql_rows` refuses a result with a warning, which MySQL gives of a value past its
    type. The second value of a guard computes with zeros, so that nothing in it can fail."""
    sql = _read(tmp_path, BEHIND_A_LEFT_JOIN.format(f"{value}, d", f"r.v {test}"))
    assert re.search(rf", {re.escape(other)}\)( AS DECIMAL\(38, 8\)\))? AS `v`", sql)


@pytest.mark.parametrize("join", ["", "    left join r on r.id == {}.id\n"])
@pytest.mark.parametrize("middle", [False, True])
def test_mysql_hides_no_failure_of_a_filter(
    tmp_path: Path, join: str, middle: bool
) -> None:
    """MySQL tests the last condition first: were the quotient of the first filter NULL in the
    guard, it would drop the row for which that filter fails."""
    let = "    let r = rows\n" if join else ""
    first = f"    from rows\n{let}{join.format('rows')}    where rows.a / rows.b > 1\n"
    relations = "table g:\n" + first + "    select rows.id, a = rows.a, b = rows.b\n"
    if middle:
        relations += "table h:\n    from g\n    where a != 9\n    select id, a, b\n"
    relations += "table q:\n    from {0}\n    where a % b < 100\n    select id\n"
    sql = _read(tmp_path, relations.format("h" if middle else "g"))
    # The filter, what the relation keeps by it, and the value that it guards.
    assert sql.count("CAST(9223372036854775807 AS SIGNED) + CAST(5 AS SIGNED)") == 3


def test_mysql_reads_no_relation_in_the_second_value_of_a_guard(tmp_path: Path) -> None:
    """An `any` has a value for a row left out as well, and MySQL would run it again."""
    value = "a / (b if any(o.id == rows.a for o in rows) else 1), d"
    sql = _read(tmp_path, BEHIND_A_LEFT_JOIN.format(value, "r.v > 5"))
    assert "`a` * 0 + (CASE WHEN NULL THEN `b` ELSE 1 END) * 0) AS `v`" in sql


def test_mysql_guards_nothing_in_the_test_of_a_guard(tmp_path: Path) -> None:
    """The tests before it have held where it is computed."""
    relations = (
        "table f:\n    from rows\n    where b != 0\n    select id, a, b, k\n"
        "table g:\n    from f\n    where a / b > 2\n    select id, v = a % b\n"
    )
    guard = _guard(_read(tmp_path, relations + READER))
    assert guard.startswith(f"(CASE WHEN `__pietto_kept` THEN (({CHECKED}) > 2) ELSE")
    assert guard.count("`__pietto_kept`") == 1


@pytest.mark.parametrize(
    "value", ["r.v / r.x", "r.x * r.v", "coalesce(r.v, 1.0) / r.x"]
)
def test_mysql_rounds_a_value_behind_a_filter(tmp_path: Path, value: str) -> None:
    """A guard reads `__pietto_bare` for `v`, which has the type of `v`."""
    sql = _read(tmp_path, BEHIND_A_LEFT_JOIN.format("x / x", f"round({value}) > 1.0"))
    assert "__pietto_bare" in sql


def test_mysql_writes_a_relation_for_each_statement_that_reads_it(
    tmp_path: Path,
) -> None:
    """A statement without an outer JOIN before one with it leaves no CASE in its SQL."""
    relations = "table g:\n    from rows\n    select id, v = a / b\n"
    joined = (
        "table q:\n    from g\n    let r = rows\n    left join r on r.id == g.id\n"
        "    where g.v > 5\n    select g.id\n"
    )
    before = "table q0:\n    from g\n    where v > 5\n    select id\n"
    alone = _read(tmp_path, relations + joined)
    assert "CASE" not in alone
    assert _read(tmp_path, relations + before + joined) == alone


@pytest.mark.parametrize(
    "where", ["a != 9", "a % id != 9"], ids=["test", "test that can fail"]
)
def test_mysql_keeps_the_row_around_out_of_the_values_in_an_any(
    tmp_path: Path, where: str
) -> None:
    """There `a` would be a column of `g`, and the `any` would run for each row."""
    relations = (
        "table g:\n    from rows\n    where b != 0\n    select id, a, b\n"
        f"table q:\n    from rows\n    where {where}\n"
        "    select id, seen = any(r.a / r.b > 5 for r in g)\n"
    )
    sql = _read(tmp_path, relations)
    assert "(CASE WHEN `_pietto_value_1`.`__pietto_kept` THEN (CASE WHEN" in sql
    assert sql.count("<> 9") == 1


@pytest.mark.parametrize(
    ("value", "computed"),
    [
        # A part without an aggregate that can fail.
        ("a / b", "MIN(`a`) DIV CAST(MIN(`b`) AS DECIMAL(65, 0))"),
        ("min(id) + a % b", "MIN(`a`) % MIN(`b`)"),
        # MySQL computes what holds an aggregate after the HAVING.
        ("count() / b", "COUNT(*) DIV CAST(`b` AS DECIMAL(65, 0))"),
        ("b % 3", "`b` % 3"),
        ("a + b", "`a` + `b`"),
    ],
)
def test_mysql_computes_an_output_of_groups_only_where_having_keeps_them(
    tmp_path: Path, value: str, computed: str
) -> None:
    """MySQL computes a part without an aggregate for each group before its HAVING."""
    groups = (
        "table q:\n    from rows\n    group by a, b\n"
        f"    select a, b, n = count(), v = {value}\n"
    )
    sql = _read(tmp_path, f"{groups}    having b != 0\n    order by v\n")
    assert sql.count(computed) == 2, "in the select list and in ORDER BY"
    assert ("MIN(`b`)" in sql) is ("MIN(`b`)" in computed)
    assert "\nHAVING\n    `b` <> 0\n" in sql
    assert "MIN(`b`)" not in _read(tmp_path, groups)


OF_JOIN = "    from rows\n    let o = rows\n    inner join o on o.id == rows.id\n"
OF_TWO = "    where o.b > rows.b\n"


def test_mysql_sorts_by_a_value_without_a_guard(tmp_path: Path) -> None:
    """MySQL can sort `rows` by the key before it joins `o`, but tests `rows` first."""
    sql = _read(
        tmp_path,
        f"table q:\n{OF_JOIN}    where o.b > rows.b and rows.b != 0\n"
        "    select rows.id\n    order by rows.a / rows.b\n",
    )
    assert sql.count("CASE WHEN") == 1
    assert "ORDER BY\n    CASE WHEN `rows`.`b` = 0 AND " in sql


@pytest.mark.parametrize(
    ("stored", "guarded"),
    [
        ("group by v\n    select v, n = count()", True),
        ("group by v\n    select v, n = count()\n    having n > 1", True),
        (
            "select:\n        id\n        v\n"
            "        n = rank() window(partition by v order by id)",
            True,
        ),
        # MySQL computes these before it reads the condition.
        ("group by id\n    select id, v = max(v)", False),
        ("group by v\n    select v = v * 2, n = count()", False),
        ("select id, v\n    order by id\n    limit 5", False),
        (
            "select:\n        id\n        v\n"
            "        n = rank() window(partition by v order by id)\n"
            "        o = rank() window(partition by id order by v)",
            False,
        ),
    ],
)
def test_mysql_guards_a_value_below_a_relation_that_it_stores(
    tmp_path: Path, stored: str, guarded: bool
) -> None:
    """MySQL pushes `v > 5` into the WHERE of `h`, after the tests there. It can read an index of
    `a` and `b` first, where only the first test needs another column."""
    for where, tested in (("id > 1", guarded), ("b != 0", False)):
        sql = _read(
            tmp_path,
            f"table g:\n    from rows\n    where {where}\n    select id, v = a / b\n"
            f"table h:\n    from g\n    {stored}\n"
            "table q:\n    from h\n    where v > 5\n    select v\n",
        )
        assert sql.count("CASE WHEN (`id` > 1) THEN (") == tested
        assert sql.count("CASE") == 1 + tested
        assert "__pietto_kept" not in sql


def test_mysql_guards_a_key_in_the_groups_that_compute_it(tmp_path: Path) -> None:
    sql = _read(
        tmp_path,
        "table h:\n    from rows\n    let v = a / b\n    where id > 1\n    group by v\n"
        "    select v, n = count()\n"
        "table q:\n    from h\n    where v > 5\n    select n\n",
    )
    select, group = re.findall(r"CASE WHEN \(`id` > 1\) THEN .* ELSE NULL END", sql)
    assert select == group


@pytest.mark.parametrize(
    ("relations", "computed"),
    [
        (
            "table f:\n    from rows\n    select id, w = a / b\n"
            "table g:\n    from f\n    where id > 1\n    group by w\n"
            "    select id = min(id), v = w, n = sum(w)\n",
            ["SUM(`w`) AS `n`", "    CASE WHEN (`id` > 1) THEN `w` ELSE NULL END\n)"],
        ),
        (
            "table f:\n    from rows\n    select id, w = a / b\n"
            "table g:\n    from f\n    where id > 1\n    select:\n"
            "        id\n        v = w\n        n = sum(w) window(partition by w)\n",
            ["SUM(`w`) OVER (PARTITION BY `w`) AS `n`"],
        ),
    ],
)
def test_mysql_computes_what_groups_and_windows_read_without_a_case(
    tmp_path: Path, relations: str, computed: list[str]
) -> None:
    """MySQL has the rows of the WHERE when it computes the argument of an aggregate or window."""
    sql = _read(tmp_path, relations + READER)
    for text in ["CASE WHEN (`id` > 1) THEN `w` ELSE NULL END", *computed]:
        assert text in sql


def test_mysql_reads_a_key_as_the_groups_have_it_beside_windows_over_them(
    tmp_path: Path,
) -> None:
    """Such a window names the key itself, which a CASE in GROUP BY would leave without a group."""
    groups = "    where id > 1\n    group by v\n    select:\n        v\n        n = count()\n"
    relation = (
        "table f:\n    from rows\n    select id, v = a / b\ntable g:\n    from f\n"
    )
    reader = "table q:\n    from g\n    where v > 5\n    select n\n"
    sql = _read(tmp_path, relation + groups + reader)
    assert sql.count("CASE WHEN (`id` > 1) THEN `v` ELSE NULL END") == 2
    window = "        o = sum(n) window(partition by v)\n"
    sql = _read(tmp_path, relation + groups + window + reader)
    assert "CASE WHEN (`id` > 1)" not in sql
    assert "GROUP BY\n    `v`\n" in sql


@pytest.mark.parametrize(
    ("where", "kept"),
    [
        # A `tinyint` can hold 2: it is as true as 1, and makes another group.
        ("p", "CASE WHEN `p` THEN TRUE ELSE FALSE END"),
        ("p and id > 1", "`p` AND (`id` > 1)"),
        ("id > 1", "`id` > 1"),
    ],
)
def test_mysql_has_one_value_for_the_rows_that_a_relation_keeps(
    tmp_path: Path, where: str, kept: str
) -> None:
    sql = _read(
        tmp_path,
        f"table h:\n    from rows\n    where {where}\n    group by a, b\n"
        "    select a, b, n = count()\n"
        "table q:\n    from h\n    where a / b > 5\n    select n\n",
    )
    assert f"\n    {kept} AS `__pietto_kept`\n" in sql
    (key,) = re.findall(r"GROUP BY\n    `a`,\n    `b`,\n    (.*)\n", sql)
    assert key in {kept, f"({kept})"}


@pytest.mark.parametrize(
    ("stored", "value", "keys"),
    [
        ("group by a, b\n    select a, b, n = count()", "a / b", ["GROUP BY"]),
        (
            "select:\n        a\n        b\n"
            "        n = rank() window(partition by a, b order by id)",
            "a / b",
            ["PARTITION BY"],
        ),
        (
            "select:\n        a\n        b\n"
            "        n = rank() window w\n        m = row_number() window w",
            "a / b",
            ["PARTITION BY"],
        ),
        ("select distinct a, b", "a / b", []),
        # MySQL has a count only once it has the groups.
        ("group by a, b\n    select a, b, n = count()", "a / b + n", None),
        ("group by k\n    select k, a = max(a), b = max(b)", "a / b", None),
    ],
)
def test_mysql_asks_a_relation_that_it_stores_for_what_it_keeps(
    tmp_path: Path, stored: str, value: str, keys: list[str] | None
) -> None:
    """The answer is a key too, since MySQL pushes no condition on another column to the rows."""
    # A condition on `a` and `b` comes after a test of `b`.
    window = "    let w = window(partition by a, b order by id)\n" * (
        "window w" in stored
    )
    for where, asked in (("id > 1", keys is not None), ("b != 0 and a > 1", False)):
        sql = _read(
            tmp_path,
            f"table h:\n    from rows\n{window}    where {where}\n    {stored}\n"
            f"table q:\n    from h\n    where {value} > 5\n    select a\n",
        )
        assert ("\n    `id` > 1 AS `__pietto_kept`\n" in sql) is asked
        assert sql.count("CASE WHEN `__pietto_kept` THEN") == asked
        assert ("__pietto_kept" in sql) is asked
        found = re.findall(r"(GROUP|PARTITION) BY\s+`a`,\s+`b`,\s+\(?`id` > 1\b", sql)
        assert [f"{key} BY" for key in found] == (keys if asked and keys else [])


def test_mysql_asks_nothing_of_a_group_without_a_key(tmp_path: Path) -> None:
    """It is there without a row as well, where no test would hold."""
    sql = _read(
        tmp_path,
        "table h:\n    from rows\n    where b != 0\n    select n = count(), m = count(a)\n"
        "table g:\n    from h\n    where n > 1\n    select id = n, v = n / m\n"
        + READER,
    )
    assert "__pietto_kept" not in sql
    assert _guard(sql).startswith("(`n` > 1) THEN (")


def test_mysql_asks_through_relations_that_it_stores(tmp_path: Path) -> None:
    """MySQL pushes the condition on `h` to `rows`, and `o` is a table that it does not read."""
    for where, asked in (
        ("rows.id > 1", True),
        ("o.b != 0", False),
        ("rows.b != 0", False),
    ):
        sql = _read(
            tmp_path,
            f"table g:\n{OF_JOIN}    where {where}\n    group by rows.a, rows.b\n"
            "    select rows.a, rows.b, n = count()\n"
            "table h:\n    from g\n    select:\n        a\n        b\n"
            "        n = rank() window(partition by a, b order by n)\n"
            "table q:\n    from h\n    where a / b > 5\n    select n\n",
        )
        assert ("\n    `rows`.`id` > 1 AS `__pietto_kept`\n" in sql) is asked
        assert ("__pietto_kept" in sql) is asked
        assert sql.count("CASE WHEN `__pietto_kept` THEN") == asked
        assert ("PARTITION BY `a`, `b`, `__pietto_kept` ORDER" in sql) is asked


def test_mysql_asks_for_what_a_relation_keeps_by_a_name_of_its_own(
    tmp_path: Path,
) -> None:
    sql = _read(
        tmp_path,
        "table g:\n    from rows\n    where b != 0\n"
        "    select id, a, b, __pietto_kept = k\n"
        "table q:\n    from g\n    where a / b > 5\n    select id\n",
    )
    assert "\n    `b` <> 0 AS `__pietto_kept2`\n" in sql
    assert "WHERE (CASE WHEN `__pietto_kept2` THEN (CASE WHEN `b` = 0" in sql


def test_mysql_keeps_the_text_of_a_value_that_no_condition_meets(
    tmp_path: Path,
) -> None:
    """MySQL stores a relation with a LIMIT."""
    relation = (
        "table g:\n    from rows\n    where b != 0\n    select id, v = a / b\n"
        "    order by id\n    limit 5\n"
    )
    sql = _read(tmp_path, relation + READER)
    assert "__pietto_kept" not in sql
    assert sql.count("CASE WHEN") == 1


def test_mysql_bounds_the_tests_of_a_chain_of_relations(tmp_path: Path) -> None:
    source = "table t0:\n    from rows\n    select id, a, b, v = a\n"
    sizes = []
    for n in range(1, 9):
        source += (
            f"table t{n}:\n    from t{n - 1}\n    where v > {n} and b != {n}\n"
            "    select id, a, b, v = v / b\n"
        )
        sql = _read(tmp_path, f"{source}{READER.replace('from g', f'from t{n}')}")
        sizes.append(len(sql))
    steps = [after - before for before, after in pairwise(sizes)]
    assert max(steps) <= 2 * min(steps)


@pytest.mark.parametrize(
    ("step", "most"),
    [
        ("{x} / p", 7),
        ("{x} / p if p != 0.0 else None", 6),
        # MySQL SQL writes the operand of a Float `round` five times.
        ("round({x} / p)", 4),
    ],
)
def test_mysql_merges_the_relations_that_divide_and_refuses_a_longer_chain(
    tmp_path: Path, step: str, most: int
) -> None:
    """A relation that a LIMIT keeps apart is stored, and MySQL stores `share` and
    `unit`, DECIMAL quotients, with fewer digits than it computes: the chain beside
    them stays merged, and the relation that passes the node limit is refused."""
    source = (
        "shape Row:\n    id: Int\n    y: Float\n    p: Float\n    n: Int\n"
        "    cost: Decimal(10, 2)\n"
        'source rows: Row = mysql.table("app.rows")\n'
        "table t1:\n    from rows\n    select id, p, share = n * 1.0 / id,"
        f" unit = cost / id, r = {step.format(x='y')}\n"
    )
    for n in range(2, most + 2):
        source += (
            f"table t{n}:\n    from t{n - 1}\n"
            f"    select id, p, share, unit, r = {step.format(x='r')}\n"
        )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")
    names = [item["name"] for item in run.json["artifacts"]]
    assert names == [f"t{n}" for n in range(1, most + 1)]
    assert not any("LIMIT" in item["sql"] for item in run.json["artifacts"])
    (refused,) = run.json["diagnostics"]
    assert refused["code"] == "PIE-B1000"
    assert (
        f"RelationIR: t{most + 1}. Its SQL has more than 100000" in refused["message"]
    )


def test_mysql_merges_a_quotient_that_a_chain_of_lets_reads(tmp_path: Path) -> None:
    """The first relation is not stored for the guards of the 26 quotients."""
    lets = "".join(
        f"    let b{n} = {f'b{n - 1}' if n > 1 else 'r'} / p\n" for n in range(1, 27)
    )
    source = (
        "shape Row:\n    id: Int\n    p: Float\n    n: Int\n"
        'source rows: Row = mysql.table("app.rows")\n'
        "table shares:\n    from rows\n    select id, p, r = n * 1.0 / id\n"
        f"table result:\n    from shares\n{lets}    select id, r = b26\n"
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")
    assert run.code == 0, run.json
    assert not any("LIMIT" in item["sql"] for item in run.json["artifacts"])


CHAINED = """table alone:
    from users
    let x = users
    left join x on users.age == 3
    select:
        age = users.age
        other = x.age
table chained:
    from users
    let x = users
    left join x on users.age == 3
    let r = users
    inner join r on users.age == r.age
    select:
        age = users.age
        other = x.age
table tested:
    from users
    let x = users
    left join x on users.age == 3
    where any(r.age == users.age for r in users)
    select:
        age = users.age
        other = x.age
table above:
    from users
    let c = chained
    left join c on c.age == users.age
    select:
        age = users.age
        other = c.other
table filtered:
    from users
    let r = users
    inner join r on users.age == r.age
    where not any(z.age == users.age for z in users)
    select:
        age = users.age
        other = r.age
table matched:
    from users
    let r = users
    inner join r on users.age == r.age and any(l.age == users.age for l in alone)
    select:
        age = users.age
        other = r.age
table asking:
    from users
    where any(l.age == users.age for l in alone)
    let r = users
    inner join r on users.age == r.age
    select:
        age = users.age
        other = r.age
"""
READ = "    select:\n        a = users.age\n"
LEFT = "    from users\n    let c = {}\n    left join c on c.age == users.age\n"
ANY = "    from users\n    where {}any(c.age == users.age{} for c in {})\n" + READ


@pytest.mark.parametrize(
    ("body", "limits"),
    [
        pytest.param(LEFT.format("chained") + READ, 1, id="left"),
        pytest.param(
            LEFT.format("chained").replace("left", "full") + READ, 3, id="full"
        ),
        pytest.param(
            LEFT.format("chained").replace("left", "inner") + READ, 0, id="inner"
        ),
        pytest.param(LEFT.format("alone") + READ, 0, id="outer join alone"),
        pytest.param(
            "    from users\n    where not any(c.age == users.age for c in chained)\n"
            + READ,
            1,
            id="not any",
        ),
        pytest.param(
            "    from users\n    where any(c.age == 1 for c in chained)\n" + READ,
            0,
            id="any without the outer row",
        ),
        pytest.param(
            "    from users\n    where not any(c.age == users.age and"
            " any(r.age == c.age for r in users) for c in alone)\n" + READ,
            1,
            id="any inside the any",
        ),
        pytest.param(ANY.format("", "", "tested"), 1, id="any in its where"),
        pytest.param(ANY.format("not ", "", "matched"), 1, id="any in its on"),
        pytest.param(ANY.format("not ", "", "asking"), 1, id="any before its join"),
        # A relation that ends in the LIMIT brings its reader no JOIN.
        pytest.param(LEFT.format("above") + READ, 1, id="over a computed one"),
        # A `not any` is an antijoin: it needs a JOIN beside it, or an outer JOIN in what it
        # reads.
        pytest.param(ANY.format("", "", "filtered"), 1, id="not any in its where"),
        pytest.param(LEFT.format("filtered") + READ, 0, id="compared not any"),
        pytest.param(
            ANY.format("", " and not any(r.other == c.age for r in alone)", "users"),
            1,
            id="not any inside the any",
        ),
        pytest.param(
            LEFT.format("chained") + "    let d = chained\n"
            "    left join d on d.age == users.age\n" + READ,
            3,
            id="two reads",
        ),
        pytest.param(
            LEFT.format("chained") + "    let d = chained\n"
            "    left join d on d.age == users.age\n"
            "    let e = chained\n    left join e on e.age == users.age\n" + READ,
            None,
            id="three reads",
        ),
    ],
)
def test_mysql_computes_once_a_relation_that_it_would_run_again(
    tmp_path: Path, body: str, limits: int | None
) -> None:
    """MySQL 8.4.12 and 8.4.13 can return wrong rows where they run the SQL of a relation with an
    outer JOIN or a `not any` filter beside another JOIN, a required `any` among them, once
    per row of an outer JOIN or an `any` that reads it: such a relation ends in a LIMIT that keeps every
    row, as does each copy of it for two reads, and a third read is refused."""
    source = f"{SOURCE}{CHAINED}query result:\n{body}"
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    if limits is None:
        (message,) = [item["message"] for item in run.json["diagnostics"]]
        assert "Its SQL reads relation chained more than once" in message
        assert (
            "MySQL 8.4.12 and 8.4.13 can return wrong rows where they compute such a relation"
            in message
        )
        assert "declare the relation again under another name" in message
        return
    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    assert sql.count("\nLIMIT 18446744073709551615\n)") == limits


@pytest.mark.parametrize(
    ("joins", "chains"),
    [
        pytest.param("right join p on users.age == p.age", 1, id="right"),
        pytest.param("full join p on users.age == p.age", 2, id="full"),
        pytest.param("left join p on users.age == p.age", 0, id="left"),
        pytest.param(
            "right join p on users.age == p.age\n    let s = users\n"
            "    inner join s on s.age == p.age\n    let t = users\n"
            "    right join t on t.age == s.age",
            2,
            id="two chains",
        ),
    ],
)
def test_mysql_computes_once_the_inputs_before_a_right_or_full_join(
    tmp_path: Path, joins: str, chains: int
) -> None:
    """MySQL runs the inputs before a RIGHT JOIN once per row of the joined one, so where
    they hold an outer JOIN and another JOIN they are one derived table that ends in the
    LIMIT: once in the SQL, or in each branch of a FULL JOIN's emulation. The JOINs after
    it can need another, which reads the first. An alias keeps the table's name free."""
    alias = "__pietto_chain" if chains == 1 else "r"
    source = (
        f"{SOURCE}query result:\n    from users\n    let x = users\n"
        f"    left join x on users.age == 3\n    let {alias} = users\n"
        f"    inner join {alias} on users.age == {alias}.age\n    let p = users\n"
        f"    {joins}\n    select:\n        a = x.age\n        b = p.age\n"
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    name = "__pietto_chain2" if chains == 1 else "__pietto_chain"
    assert sql.count(f"\nLIMIT 18446744073709551615\n) AS `{name}`\n") == chains
    assert sql.count(") AS `__pietto_full`") == joins.startswith("full")


def test_a_float_keeps_its_type_through_the_table_of_the_inputs_before_a_join(
    tmp_path: Path,
) -> None:
    """`age * 0.01` is a DECIMAL, also once the derived table before the RIGHT JOIN holds it."""
    source = (
        f"{SOURCE}table f:\n    from users\n    select:\n        age\n        amount = age * 0.01\n"
        "query result:\n    from f\n    let x = users\n    left join x on f.age == 3\n"
        "    let r = users\n    inner join r on f.age == r.age\n    let p = users\n"
        "    right join p on f.age == p.age\n    where f.amount == p.age\n"
        "    select:\n        a = x.age\n"
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    amount = re.search(r"`f`\.`amount` AS (`__pietto_chain_\d+`)", sql)
    assert amount, sql
    port = f"`__pietto_chain`.{amount[1]}"
    assert sql.endswith(
        f"\nWHERE {port} = `p`.`age` AND {port} <= `p`.`age` AND {port} >= `p`.`age`"
    )


@pytest.mark.parametrize(
    ("condition", "compared"),
    [
        pytest.param("not any(r.age == c.age for r in users)", 0, id="alone"),
        pytest.param(
            "not any(r.age == c.age for r in users) and any(r.age == c.age for r in users)",
            1,
            id="beside an any",
        ),
    ],
)
def test_mysql_compares_a_not_any_beside_an_any_that_it_may_run_again(
    tmp_path: Path, condition: str, compared: int
) -> None:
    """MySQL 8.4.12 and 8.4.13 return wrong rows too where they run the antijoin of a `not any` beside
    the semijoin of an `any` once per outer row: in a test's own condition, which no
    relation holds, the `not any` compares with 1, so MySQL makes no antijoin of it."""
    body = ANY.format("", f" and {condition}", "users")
    run = cli_public.emit_sql(
        tmp_path, f"{SOURCE}query result:\n{body}", "mysql", "--format", "json"
    )

    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    assert sql.count(") = 1)") == compared


# Each asof JOIN reads a LATERAL table that MySQL fills again for each row of the relation
# before it.
PRICED = """shape Order:
    id: Int
    kind: Int
    day: Timestamp
    cost: Int | None
shape Price:
    price_key = unique(kind, day)
    kind: Int
    day: Timestamp
    price: Int
source orders: Order = mysql.table("app.orders")
source parts: Order = mysql.table("app.parts")
source prices: Price = mysql.table("app.prices")
table priced:
    from orders
    asof left join prices on prices.kind == orders.kind and prices.day <= orders.day
    select:
        id = orders.id
        price = prices.price
table partly:
    from orders
    left join parts on parts.id == orders.id
    select:
        id = orders.id
        kind = orders.kind
        day = orders.day
        cost = parts.cost
table asked:
    from orders
    where any(p.id == orders.id for p in parts)
    select:
        id
        kind
        day
table charged:
    from orders
    asof inner join prices on prices.kind == orders.kind and prices.day <= orders.day
    select:
        id = orders.id
        price = prices.price
"""
LATEST = (
    "    asof left join prices on prices.kind == {0}.kind and prices.day <= {0}.day\n"
)
ASOF = LATEST.format("orders")
PART = "    {} join parts on parts.id == orders.id\n"
LEFTS = "".join(
    f"    let p{n} = parts\n    left join p{n} on p{n}.id == orders.id\n"
    for n in range(3)
)
LEFTS_TESTED = "    where p0.cost > 1 and p1.cost > 1 and p2.cost > 1\n"


@pytest.mark.parametrize(
    ("body", "having", "limits"),
    [
        pytest.param(
            "    from orders\n" + PART.format("inner") + ASOF, 1, 0, id="inner"
        ),
        pytest.param("    from orders\n" + PART.format("left") + ASOF, 0, 0, id="left"),
        pytest.param(
            "    from orders\n" + ASOF + PART.format("inner"), 1, 0, id="after"
        ),
        # MySQL makes an INNER JOIN of a LEFT JOIN whose row without a match a later condition
        # drops, and the LIMIT keeps that condition out of the LEFT JOIN.
        pytest.param(
            "    from orders\n"
            + PART.format("left")
            + ASOF
            + "    where parts.cost > 1\n",
            0,
            1,
            id="left, then a condition on it",
        ),
        pytest.param(
            "    from orders\n"
            + ASOF
            + PART.format("left")
            + "    where parts.cost > 1\n",
            1,
            0,
            id="a left after it, then a condition on it",
        ),
        pytest.param(
            "    from orders\n"
            + PART.format("left")
            + ASOF
            + "    where orders.cost > 1\n",
            0,
            0,
            id="left, then another condition",
        ),
        pytest.param(
            "    from partly\n"
            + LATEST.format("partly")
            + "    where partly.cost > 1\n",
            0,
            1,
            id="a condition on a LEFT JOIN in a relation",
        ),
        pytest.param(
            "    from orders\n"
            + ASOF
            + "    where any(p.id == orders.id for p in parts)\n",
            1,
            0,
            id="an any after it",
        ),
        pytest.param(
            "    from orders\n"
            + ASOF
            + "    where not any(p.id == orders.id for p in parts)\n",
            0,
            0,
            id="a not any after it",
        ),
        pytest.param(
            "    from asked\n" + LATEST.format("asked"), 1, 0, id="an any before it"
        ),
        pytest.param(
            "    from orders\n    inner join priced on priced.id == orders.id\n",
            1,
            0,
            id="in a relation that a JOIN reads",
        ),
        pytest.param(
            "    from orders\n    left join priced on priced.id == orders.id\n",
            0,
            0,
            id="in a relation that a LEFT JOIN reads",
        ),
        # Each read has its own copy of the relation's SQL, and the relation keeps its own.
        pytest.param(
            "    from priced\n    let other = priced\n"
            "    inner join other on other.id == priced.id\n",
            3,
            0,
            id="in a relation that is read twice",
        ),
        pytest.param(
            "    from orders\n    inner join parts on parts.id == orders.id"
            " and any(c.id == orders.id for c in charged)\n",
            1,
            0,
            id="in the any of an INNER JOIN",
        ),
        pytest.param(
            "    from orders\n    where any(\n        p.id == orders.id and"
            " any(c.id == p.id for c in charged) for p in parts\n    )\n",
            1,
            0,
            id="in the any of an any",
        ),
        # Under the RIGHT JOIN MySQL makes no semijoin of the outer `any`, but one of the inner.
        pytest.param(
            "    from orders\n    where any(\n        c.id == orders.id and"
            " any(p.id == c.id for p in parts) for c in charged\n    )\n"
            "    right join partly on partly.id == orders.id\n",
            1,
            0,
            id="beside the any of an any before a RIGHT JOIN",
        ),
        # One relation holds all of the LEFT JOINs, or the asof JOIN before them.
        pytest.param(
            "    from orders\n" + LEFTS + ASOF + LEFTS_TESTED,
            0,
            1,
            id="several lefts, then a condition on them",
        ),
        pytest.param(
            "    from orders\n" + ASOF + LEFTS + LEFTS_TESTED,
            1,
            0,
            id="several lefts after it, then a condition on them",
        ),
    ],
)
def test_mysql_keeps_a_lateral_table_apart_from_the_joins_beside_it(
    tmp_path: Path, body: str, having: int, limits: int
) -> None:
    """MySQL 8.4.12 joins an asof JOIN's rows to the wrong rows where a hash JOIN that feeds
    it goes to disk: the other JOINs of such a SELECT, a required `any` among them, stand
    in a relation that MySQL does not merge, and outer JOINs, which it runs right, stay."""
    source = f"{PRICED}query result:\n{body}    select:\n        a = 1\n"
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    assert sql.count("\nHAVING TRUE\n)") == having
    assert sql.count("\nLIMIT 18446744073709551615\n)") == limits


def test_mysql_keeps_an_ordered_relation_apart_from_a_join_by_the_limit(
    tmp_path: Path,
) -> None:
    """No HAVING can follow the ORDER BY of the relation with the asof JOIN."""
    source = (
        PRICED + "    order by:\n        orders.id\nquery result:\n    from orders\n"
        "    inner join charged on charged.id == orders.id\n    select:\n        a = 1\n"
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    assert "HAVING TRUE" not in sql
    assert sql.count("\nLIMIT 18446744073709551615\n)") == 1


PRICED_CHAIN = (
    "table kept:\n    from orders\n"
    + ASOF
    + PART.format("inner")
    + "    let other = parts\n    right join other on other.id == parts.cost\n"
    "    select:\n        id = other.id\n        price = prices.price\n"
)


@pytest.mark.parametrize(
    ("kept", "reads", "copied"),
    [
        pytest.param(PRICED_CHAIN, 2, True, id="before a right join"),
        pytest.param(PRICED_CHAIN, 3, False, id="before a right join, three reads"),
        pytest.param(
            "table kept:\n    from priced\n    group by:\n        id\n"
            "    select:\n        id\n        price = max(price)\n",
            2,
            True,
            id="below a group",
        ),
        pytest.param(
            "table kept:\n    from priced\n    select:\n        id\n        price\n"
            "    order by:\n        price\n    limit 1\n",
            2,
            False,
            id="below an authored limit",
        ),
    ],
)
def test_mysql_copies_a_relation_with_an_asof_join(
    tmp_path: Path, kept: str, reads: int, copied: bool
) -> None:
    """The unique of the joined shape leaves an asof JOIN one latest row, so its `LIMIT 1`
    picks among no tied rows and each of two reads takes a copy of the relation's SQL."""
    names = ["first", "second", "third"][:reads]
    joins = "".join(
        f"    let {name} = kept\n    left join {name} on {name}.id == orders.id\n"
        for name in names
    )
    source = f"{PRICED}{kept}query result:\n    from orders\n{joins}    select:\n"
    source += "".join(f"        {name} = {name}.price\n" for name in names)
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == (0 if copied else 1), run.json
    if not copied:
        assert run.codes == ["PIE-B1000"]
        message = run.json["diagnostics"][0]["message"]
        assert "reads relation kept more than once" in message
        return
    sql = run.json["artifacts"][-1]["sql"]
    assert "JOIN `kept`" not in sql
    for name in names:
        assert f"\nLIMIT 18446744073709551615\n) AS `{name}`" in sql


def test_mysql_refuses_a_value_that_each_table_doubles_over_an_outer_join(
    tmp_path: Path,
) -> None:
    """A column of a LEFT JOIN that each of 40 tables reads twice stays one column of it to
    the rule above, and the relation is refused for its size."""
    source = (
        PRICED
        + "table t0:\n    from partly\n"
        + LATEST.format("partly")
        + "    select:\n        id = partly.id\n        x = partly.cost\n"
        + "".join(
            f"table t{n}:\n    from t{n - 1}\n    select:\n        id\n        x = x + x\n"
            for n in range(1, 40)
        )
        + "query result:\n    from t39\n    where x > 3\n    select a = id\n"
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert (run.code, set(run.codes)) == (1, {"PIE-B1000"})
    assert "100000 expression nodes" in run.json["diagnostics"][0]["message"]


@pytest.mark.parametrize("name", ["__pietto_chain", "__pietto_full"])
@pytest.mark.parametrize("join", ["right", "full"])
def test_mysql_derived_tables_take_no_name_of_a_relation(
    tmp_path: Path, name: str, join: str
) -> None:
    """A file may name a relation as Pietto names its derived tables: they take the next
    free name, also in a statement that does not read that relation."""
    shape = (
        "    from users\n    let x = users\n    left join x on users.age == 3\n"
        "    let r = users\n    inner join r on users.age == r.age\n"
    )
    source = (
        f"{SOURCE}table {name}:\n{shape}{READ}query result:\n{shape}    let f = users\n"
        f"    full join f on f.age == users.age\n    let p = users\n"
        f"    {join} join p on users.age == p.age\n{READ}"
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    assert f") AS `{name}2`" in sql
    assert f") AS `{name}`" not in sql


PUSHED = """shape Item:
    id: Int
    a: Int | None
    b: Int | None
    k: Int | None
source t: Item = mysql.table("t")
source u: Item = mysql.table("u")
source v: Item = mysql.table("v")
"""
JOINED = """    from t
    let j = v
    inner join j on t.k == j.k
    let r = u
    {} join r on t.a == r.b
"""
OUTPUTS = "        i = t.id\n        jb = j.b\n        rb = r.b\n"
COUNTED = "        n = count(){}\n"
KEPT = r"(?:`\w+`\.)?`{}`\)? {}COALESCE\(((?:`\w+`\.)?`{}`), \1\)"
TESTED = "query q:\n    from g\n    where {}\n    select:\n        i\n"
READ_IT = TESTED.format("jb == rb")
GROUPED = "table g:\n{}    group by t.id, j.b, r.b\n    select:\n" + OUTPUTS
GROUPED += COUNTED.format("")
# MySQL refills the asof JOIN's table for each row, so the JOINs before it stand apart.
TIMED = """shape Timed:
    id: Int
    kind: Int
    day: Timestamp
shape Price:
    price_key = unique(kind, day)
    kind: Int
    day: Timestamp
source s: Timed = mysql.table("s")
source p: Price = mysql.table("p")
query q:
    from s
    {} join t on t.a == s.kind
    {} join u on u.a == t.b
    asof left join p on p.kind == s.kind and p.day <= s.day
    where {}
    select:
        i = s.id
        day = p.day
"""


@pytest.mark.parametrize(
    ("source", "held"),
    [
        *(
            pytest.param(
                GROUPED.format(JOINED.format("left")) + TESTED.format(test),
                held,
                id=test,
            )
            for test, held in {
                "jb == rb": ("jb", "= ", "rb"),
                "not jb != rb": ("jb", "<> ", "rb"),
                "jb in (rb)": ("jb", r"IN \(", "rb"),
                "jb == rb or 1 == 2": ("jb", "= ", "rb"),
                "+jb == rb": ("jb", "= ", "rb"),
                "jb != rb": None,
                "jb in (rb, 3)": None,
            }.items()
        ),
        pytest.param(
            GROUPED.format(JOINED.format("left"))
            + "query q:\n    from t\n    where any(z.jb == z.rb and z.i == t.id for z in g)\n"
            "    select:\n        id\n",
            ("jb", "= ", "rb"),
            id="in an any",
        ),
        pytest.param(
            GROUPED.format(JOINED.format("left"))
            + "query q:\n    from t\n    let z = g\n    inner join z on z.i == t.id and z.jb == z.rb\n"
            "    select:\n        i = t.id\n",
            ("jb", "= ", "rb"),
            id="in an on",
        ),
        pytest.param(
            GROUPED.format(JOINED.format("right")) + TESTED.format("rb == jb"),
            ("rb", "= ", "jb"),
            id="right",
        ),
        pytest.param(
            GROUPED.format(JOINED.format("left")).replace("table g", "table h")
            + "table g:\n    from h\n    group by i, jb, rb\n    select:\n        i\n        jb\n"
            f"        rb\n        m = count()\n{READ_IT}",
            ("jb", "= ", "rb"),
            id="a relation between",
        ),
        pytest.param(
            GROUPED.format(JOINED.format("left"))
            + f"    order by i\n    limit 9\n{READ_IT}",
            None,
            id="limited",
        ),
        pytest.param(
            f"query q:\n{JOINED.format('full')}    where j.b == r.b\n    select:\n"
            "        i = t.id\n",
            ("__pietto_full_1", "= ", "__pietto_full_2"),
            id="full",
        ),
        pytest.param(
            f"table g:\n{JOINED.format('left')}    select:\n{OUTPUTS}"
            f"{COUNTED.format(' window(partition by r.b, j.b)')}{READ_IT}",
            ("jb", "= ", "rb"),
            id="partition keys",
        ),
        pytest.param(
            f"query q:\n{JOINED.format('left')}    select:\n{OUTPUTS}"
            f"{COUNTED.format(' window(partition by r.b, j.b)')}"
            "    qualify n > 0 and jb == rb\n",
            ("jb", "= ", "rb"),
            id="qualify",
        ),
        pytest.param(
            "table c:\n    from u\n    group by b\n    select:\n        b\n        n = count()\n"
            f"table g:\n{JOINED.format('left').replace('r = u', 'r = c')}"
            "    group by t.id, j.b, r.n\n    select:\n        i = t.id\n        jb = j.b\n"
            f"        rb = r.n\n{COUNTED.format('')}{READ_IT}",
            ("jb", "= ", "rb"),
            id="a count of another relation",
        ),
        pytest.param(
            "table c:\n    from u\n    select:\n        b\n        a = a + 0\n"
            "table g:\n    from t\n    let r = c\n    full join r on t.a == r.b\n"
            "    let w = v\n    left join w on t.k == w.k\n    group by t.id, r.a, w.b\n"
            "    select:\n        i = t.id\n        jb = r.a\n        rb = w.b\n"
            f"{COUNTED.format('')}{READ_IT}",
            ("jb", "= ", "rb"),
            id="a computed column of a full join",
        ),
        pytest.param(
            f"table g:\n{JOINED.format('left')}    select:\n{OUTPUTS}"
            f"{COUNTED.format(' window(partition by j.b)')}{READ_IT}",
            None,
            id="no partition key",
        ),
        pytest.param(
            f"table g:\n{JOINED.format('left')}    select:\n{OUTPUTS}"
            f"{COUNTED.format(' window(partition by r.b, j.b)')}    qualify n > 0\n{READ_IT}",
            None,
            id="qualified",
        ),
        pytest.param(
            "table c:\n    from u\n    select:\n        b\n        a = 1 if a is None else a\n"
            f"query q:\n{JOINED.format('left').replace('r = u', 'r = c')}    select:\n{OUTPUTS}"
            f"{COUNTED.format(' window(partition by r.b, j.b, t.a, r.a)')}"
            "    qualify n > 0 and jb == rb and t.a == r.a\n",
            None,
            id="a limited qualify",
        ),
        pytest.param(
            f"table g:\n{JOINED.format('left')}    select:\n"
            f"{OUTPUTS.replace('t.id', 't.id + 0')}query q:\n    from t\n"
            "    where any(z.jb == z.rb and z.i == t.id for z in g)\n    select:\n        id\n",
            None,
            id="a limited relation in an any",
        ),
        *(
            pytest.param(
                "table c:\n    from t\n    select:\n        id\n        b\n        k\n"
                "        a = a + 0\ntable g:\n    from c\n    let r = u\n"
                "    left join r on c.b == r.b\n    let s = v\n    left join s on r.k == s.k\n"
                "    let w = v\n    right join w on s.a == w.b\n"
                f"    group by c.id, {one}, {other}\n    select:\n        i = c.id\n"
                f"        jb = {one}\n        rb = {other}\n{COUNTED.format('')}"
                + TESTED.format("rb == jb"),
                held,
                id=f"{one} and {other} after a chain of joins",
            )
            for one, other, held in (
                ("c.k", "s.b", None),
                ("c.a", "w.a", ("rb", "= ", "jb")),
            )
        ),
        pytest.param(
            f"table g:\n{JOINED.format('left')}    select:\n{OUTPUTS}{READ_IT}",
            None,
            id="merged",
        ),
        pytest.param(
            TIMED.format("left", "inner", "u.b == t.k"),
            ("__pietto_chain_3", "= ", "__pietto_chain_4"),
            id="in a derived table that ends in HAVING TRUE",
        ),
        pytest.param(
            TIMED.format("inner", "left", "t.k == u.b"),
            None,
            id="in a derived table that ends in a LIMIT",
        ),
        pytest.param(
            GROUPED.format(JOINED.format("inner")) + READ_IT,
            None,
            id="no outer join",
        ),
    ],
)
def test_mysql_keeps_the_test_of_an_outer_join_beside_an_equality_that_it_pushes(
    tmp_path: Path, source: str, held: tuple[str, str, str] | None
) -> None:
    """MySQL 8.4.12 pushes `jb = rb` into the stored relation, where it then drops the test of
    `t.a` from the LEFT JOIN on `t.a = r.b`: `COALESCE(rb, rb) = jb` is no such equality."""
    run = cli_public.emit_sql(tmp_path, PUSHED + source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    assert sql.count("COALESCE(") == (held is not None)
    assert misread_equalities(sql) == ([(1, 1)] if held else [])
    if held:
        assert re.search(KEPT.format(*held), sql), sql
        plain = re.sub(r"COALESCE\((`[^)]*`), \1\)", r"\1", sql)
        assert misread_equalities(plain) == [(1, None)]

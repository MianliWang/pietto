from __future__ import annotations

import re
from itertools import pairwise
from pathlib import Path

from _pietto_sql_mysql_case import mysql_lower
import _pietto_cli_public as cli_public
import _pietto_sql_keyed_antijoins as keyed_antijoins
import pytest
from _pietto_sql_emission_document import without_alias_digest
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


# `Float(id) * 0.00001`, which fails where the product of two numbers rounds to zero.
TINY = (
    "CASE WHEN ((CAST(`id` AS DOUBLE)) * 1e-05) = 0 AND (CAST(`id` AS DOUBLE)) <> 0 "
    "AND 1e-05 <> 0 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) "
    "ELSE (CAST(`id` AS DOUBLE)) * 1e-05 END"
)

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
                "ANY_VALUE(`x`) + 0 AS `shown`",
                "GROUP BY\n    `x` + 0,\n    `k` COLLATE utf8mb4_0900_bin\n",
                "HAVING\n    MIN(`x`) > 0.5e0\n",
                "ORDER BY\n    ANY_VALUE(`x`) DESC,\n    "
                "ANY_VALUE(`readings`.`k`) COLLATE utf8mb4_0900_bin ASC",
            ],
            id="group by",
        ),
        pytest.param(
            # `x` in a test that is a key too: MySQL knows it as the GROUP BY writes it.
            "    let high = x > 0.5\n    group by x, high\n"
            "    select:\n        x\n        high\n        n = count()\n",
            [
                "ANY_VALUE(`x`) + 0 AS `x`,\n    `x` > 0.5e0 AS `high`,\n",
                "GROUP BY\n    `x` + 0,\n    `x` > 0.5e0",
            ],
            id="group by a Float and a test of it",
        ),
        pytest.param(
            # An exact number has one zero, and MySQL knows the key only as the GROUP BY
            # writes it.
            "    let half = id * 0.5\n    group by half\n"
            "    select half, twice = half * 2, n = count()\n"
            "    qualify rank() window(order by n) < 9\n    order by half\n",
            [
                "    CAST(MIN(`id` * 0.5) AS DECIMAL(20, 1)) AS `half`,\n"
                "    CAST(MIN(`id` * 0.5) * 2 AS DECIMAL(21, 1)) AS `twice`,\n",
                "    CAST(MIN(`id` * 0.5) AS DECIMAL(20, 1)) AS `__pietto_qualify_1`\n",
                "GROUP BY\n    `id` * 0.5\n",
            ],
            id="group by a product with an exact number",
        ),
        pytest.param(
            # A Float over an Int, its literals written with an exponent, beside an exact key.
            "    let tiny = -(Float(id) * 0.00001)\n"
            "    let huge = Float(id) * 1.5 if id > 0 else 10000000000000000.0\n"
            "    let half = id * 0.5 if id > 0.00001 else 0.5\n"
            "    group by tiny, huge, half\n"
            "    select tiny, huge, half, twice = tiny * 2, n = count()\n",
            [
                f"    ANY_VALUE(-({TINY})) + 0 AS `tiny`,\n",
                "ELSE 1e+16 END) + 0 AS `huge`,\n",
                "ELSE 0.5 END) AS DECIMAL(20, 1)) AS `half`,\n",
                f"    (ANY_VALUE(-({TINY})) + 0) * 2.0e0 AS `twice`,\n",
                f"GROUP BY\n    -({TINY}) + 0,\n",
                "ELSE 1e+16 END + 0,\n",
                "THEN (`id` * 0.5) ELSE 0.5 END",
            ],
            id="group by a Float over an Int and an exact number",
        ),
        pytest.param(
            # A key that is read for its groups alone, as a HAVING keeps some of them.
            "    group by x, y\n    select x, y, n = count(), share = x / y\n"
            "    having y != 0\n",
            [
                "ELSE (MIN(`x`) + 0) / (MIN(`y`) + 0) END AS `share`",
                "HAVING\n    MIN(`y`) <> 0.0e0",
            ],
            id="a quotient of the groups that a HAVING keeps",
        ),
        pytest.param(
            "    let by_x = window(partition by x order by k)\n    group by x, k\n"
            "    select:\n        x\n        k\n        r = row_number() window by_x\n"
            "        p = lag(x) window(partition by k order by x)\n"
            "        m = max(x) window(partition by x)\n        n = count()\n",
            [
                "LAG((ANY_VALUE(`x`) + 0)) OVER (PARTITION BY ANY_VALUE(`k`) COLLATE utf8mb4_0900_bin ORDER BY ANY_VALUE(`x`) ASC)",
                "MAX(ANY_VALUE(`x`)) OVER (PARTITION BY ANY_VALUE(`x`) + 0) + 0 AS `m`",
                "GROUP BY\n    `x` + 0,\n    `k` COLLATE utf8mb4_0900_bin\n",
                "`by_x` AS (PARTITION BY ANY_VALUE(`x`) + 0 "
                "ORDER BY ANY_VALUE(`k`) COLLATE utf8mb4_0900_bin ASC)",
            ],
            id="windows over groups",
        ),
        pytest.param(
            "    select distinct x, k\n    order by x, k\n    limit 5\n",
            [
                "    ANY_VALUE(`x`) + 0 AS `x`,\n    ANY_VALUE(`k`) AS `k`\n",
                "GROUP BY\n    `x` + 0,\n    `k` COLLATE utf8mb4_0900_bin\n",
                "ORDER BY\n    ANY_VALUE(`readings`.`x`) ASC,\n    "
                "ANY_VALUE(`readings`.`k`) COLLATE utf8mb4_0900_bin ASC\nLIMIT 5",
            ],
            id="distinct",
        ),
        pytest.param(
            # The bare key `k` is the name of an output too, which MySQL warns of (1052).
            "    select distinct:\n        k = x\n        K = k\n",
            ["GROUP BY\n    `x` + 0,\n    `__pietto_input1`.`k`"],
            id="distinct under names that differ in case",
        ),
        pytest.param(
            "    select:\n        id\n"
            "        r = rank() window(partition by x, k order by y desc)\n",
            [
                "OVER (PARTITION BY `x` + 0, `k` COLLATE utf8mb4_0900_bin ORDER BY `y` DESC)"
            ],
            id="partition by",
        ),
        pytest.param(
            "    select n = count_distinct(x, id), one = count_distinct(x)\n",
            ["COUNT(DISTINCT `x` + 0, `id`) AS `n`", "COUNT(DISTINCT `x`) AS `one`"],
            id="count_distinct",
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
        assert part in without_alias_digest(artifact["sql"])
    assert "DISTINCT\n" not in artifact["sql"]


PLANTS = (
    "shape Order:\n    id: Int\n    plant: Int | None\n    weight: Int\n"
    'source orders: Order = mysql.table("orders")\n'
)


def test_a_grouped_window_is_ordered_and_limited_in_an_outer_select(
    tmp_path: Path,
) -> None:
    """MySQL 8.4.12 can return such groups in the order of the GROUP BY keys, and a LIMIT
    beside them then keeps other groups; the outer SELECT sorts the finished rows."""
    ranked = (
        "    from orders\n    group by plant\n    select:\n        plant\n"
        "        n = count()\n        r = rank() window(order by plant)\n"
        "    order by plant{key}\n    limit 3\n"
    )
    plain = ranked.replace("        r = rank() window(order by plant)\n", "")
    source = PLANTS
    for name, body in (("ranked", ranked), ("plain", plain)):
        source += f"query {name}:\n{body.format(key='')}"
        source += f"query {name}_first:\n{body.format(key=' nulls first')}"
    source += f"table kept:\n{ranked.format(key='')}query reader:\n    from kept\n    select plant\n"
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")
    assert run.code == 0, run.json
    sql = {item["name"]: item["sql"] for item in run.json["artifacts"]}

    for name, keys in (
        ("ranked", "`plant` IS NULL, `plant` ASC"),
        ("ranked_first", "`plant` ASC"),
        ("kept", "`plant` IS NULL, `plant` ASC"),
    ):
        inner, _, outer = sql[name].partition(") AS `__pietto_order`")
        assert "GROUP BY" in inner and "LIMIT" not in inner
        assert outer == f"\nORDER BY\n    {keys}\nLIMIT 3"
    assert ") AS `__pietto_order`\nORDER BY\n" in sql["reader"]
    for name in ("plain", "plain_first"):
        assert "__pietto_order" not in sql[name]
        assert sql[name].endswith("LIMIT 3")


def test_an_outer_order_refuses_outputs_that_differ_only_in_case(
    tmp_path: Path,
) -> None:
    source = PLANTS + (
        "query q:\n    from orders\n    group by plant\n    select:\n        plant\n        N = count()\n"
        "        n = rank() window(order by plant)\n    order by N\n"
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")
    (refused,) = run.json["diagnostics"]
    assert refused["code"] == "PIE-B1000"
    assert (
        "Its SQL orders a derived table with outputs N and n, whose names MySQL compares "
        "without case; rename one of them"
    ) in refused["message"]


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
        half = Float(-1.5)
        plain = Float(1.5)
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
    "`a` AS DOUBLE) = ((CAST(`users`.`age` AS DOUBLE)) + 0)",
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


def with_bare_names(sql: str) -> str:
    """The statement with each SELECT of all rows of a CTE, by which it reads one more than
    once that MySQL keeps, read by the CTE's bare name."""
    read = r"\(\nSELECT \*\nFROM (`\w+`)\nLIMIT 18446744073709551615\n\)"
    return re.sub(read, r"\1", re.sub(rf"{read} AS \1", r"\1", sql))


@pytest.mark.parametrize(
    ("before", "body", "limited", "written"),
    [
        # A HAVING reads a key by MIN where MySQL would miss it.
        pytest.param(
            LOUD,
            "    from loud\n    group by:\n        name\n"
            '    select:\n        who = name\n        n = count()\n    having who == "A"\n',
            [],
            "HAVING\n    MIN(ANY_VALUE(`name`)) = 'A' COLLATE utf8mb4_0900_bin",
            id="having under another label",
        ),
        pytest.param(
            LOUD + "table again:\n    from loud\n    select:\n        who = name\n",
            "    from again\n    group by:\n        who\n"
            '    select:\n        x = lower(who)\n        n = count()\n    having x == "a"\n',
            [],
            f"HAVING\n    {mysql_lower('MIN(ANY_VALUE(`who`))')} = 'a' COLLATE utf8mb4_0900_bin",
            id="having inside an output, through a plain column",
        ),
        pytest.param(
            LOUD,
            JOIN_LOUD + "    group by:\n        l.name\n"
            '    select:\n        who = l.name\n        n = count()\n    having who == "A" or n > 1\n',
            [],
            "HAVING\n    (MIN(ANY_VALUE(`l`.`name`)) = 'A' COLLATE utf8mb4_0900_bin) OR (COUNT(*) > 1)",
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
            "HAVING\n    MIN(ANY_VALUE(`name`)) = 'A' COLLATE utf8mb4_0900_bin",
            id="unchanged: having under its own label",
        ),
        pytest.param(
            LOUD,
            JOIN_LOUD + "    group by:\n        l.name\n"
            '    select:\n        who = l.name\n        n = count()\n    having who == "A"\n',
            [],
            "HAVING\n    MIN(ANY_VALUE(`l`.`name`)) = 'A' COLLATE utf8mb4_0900_bin",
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
            "FROM `loud` AS `__pietto_input1`\n"
            "GROUP BY\n    `__pietto_input1`.`mail` COLLATE utf8mb4_0900_bin,\n    `age`",
            id="a key whose name is another output",
        ),
        pytest.param(
            LOUD,
            "    from loud\n    group by:\n        mail\n        age\n"
            "    select:\n        mail\n        Mail = age\n        n = count()\n",
            [],
            "GROUP BY\n    `__pietto_input1`.`mail` COLLATE utf8mb4_0900_bin,\n    `age`",
            id="a key whose name two outputs have but for case",
        ),
        pytest.param(
            LOUD,
            "    from loud\n    select:\n        age = mail\n"
            "        n = count() window(partition by age)\n",
            [],
            "COUNT(*) OVER (PARTITION BY `__pietto_input1`.`age`) AS `n`",
            id="a window key whose name is another output",
        ),
        pytest.param(
            LOUD,
            JOIN_LOUD + "    group by:\n        users.email\n        l.mail\n"
            "    select:\n        email = l.mail\n        n = count()\n",
            [],
            "FROM `app`.`users` AS `__pietto_input1`\n"
            "INNER JOIN `loud` AS `l` ON `__pietto_input1`.`age` = `l`.`age`\n"
            "GROUP BY\n    `__pietto_input1`.`email` COLLATE utf8mb4_0900_bin,\n    `l`.`mail` COLLATE utf8mb4_0900_bin",
            id="a key of a table that the other relation reads too",
        ),
        pytest.param(
            LOUD,
            JOIN_LOUD + "    select:\n        age = l.mail\n    order by users.age\n",
            [],
            "ORDER BY\n    `__pietto_input1`.`age` ASC",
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
            "GROUP BY\n    `one` COLLATE utf8mb4_0900_bin,\n    `two` COLLATE utf8mb4_0900_bin",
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
            "WHERE (`m`.`email` = 'a' COLLATE utf8mb4_0900_bin) AND (`m`.`minus` < `users`.`age`)",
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
            "WHERE (`city` = 'a' COLLATE utf8mb4_0900_bin) AND (`one` = `age`)",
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
            "ORDER BY\n    `marked`.`one` ASC,\n    `m`.`one` IS NULL, `m`.`one` ASC",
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
            "ORDER BY\n    `marked`.`one` * 2 ASC,\n    (`m`.`one` * 2) IS NULL, `m`.`one` * 2 ASC",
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
            # A guard of the condition would read it within an IF.
            STAMPED,
            STAMPS + "    where g.gone is None\n    select users.email\n",
            ["stamped"],
            "WHERE `g`.`gone` IS NULL",
            id="a Timestamp column that a condition tests for None",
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
                    "WHERE COALESCE(NULLIF(`half`, `score`)) IS NULL",
                ),
                (
                    "a computed constant beside a Decimal",
                    "    from marked\n    where nullif(minus, Decimal(age)) is None\n    select age\n",
                    "WHERE COALESCE((NULLIF(`minus`, CAST(`age` AS DECIMAL(19, 0))) "
                    "+ CAST(0 AS DECIMAL(1, 0)))) IS NULL",
                ),
                (
                    "an expression over constants",
                    "    from marked\n    where nullif(-plain + one, score) is None\n    select age\n",
                    "WHERE COALESCE(NULLIF(((-`plain`) + `one`), `score`)) IS NULL",
                ),
                (
                    "a computed constant in an any",
                    "    from users\n    where any(nullif(r.half, r.score) is not None for r in marked)\n"
                    "    select age\n",
                    "`half`, `_pietto_value_1`.`score`)) IS NOT NULL",
                ),
                (
                    "an expression in an any",
                    "    from users\n    where any(nullif(abs(r.plain), r.score) is None for r in marked)\n"
                    "    select age\n",
                    "COALESCE(NULLIF(ABS(`_pietto_value_1`.`plain`), ",
                ),
                (
                    "a constant behind a JOIN",
                    "    from users\n    let m = marked\n    inner join m on users.email == m.email\n"
                    "    where nullif(m.half, Float(users.age)) is None\n    select age = users.age\n",
                    "WHERE COALESCE(NULLIF(`m`.`half`, (CAST(`users`.`age` AS DOUBLE)))) IS NULL",
                ),
                (
                    "within the second value of another",
                    "    from marked\n    select z = nullif(score, nullif(half, nullif(-plain, score)))\n",
                    "NULLIF(`score`, COALESCE(NULLIF(`half`, COALESCE(NULLIF((-`plain`), `score`)))))",
                ),
                (
                    "a GROUP BY key and its output",
                    "    from marked\n    let z = nullif(-one, age)\n    group by z\n    select z, n = count()\n",
                    "GROUP BY\n    COALESCE(NULLIF((CAST(0 AS SIGNED) - `one`), `age`))",
                ),
                (
                    "a constant that an any picks",
                    f"    from marked\n    where nullif(half if {APART} else 2.5, score) is None\n    select age\n",
                    f"WHERE COALESCE(NULLIF((CASE WHEN {APART_SQL} THEN `half` ELSE 2.5e0 END), `score`)) IS NULL",
                ),
                (
                    "a constant that a not any picks",
                    f"    from marked\n    where nullif(half if not {APART} else 2.5, score) is not None\n    select age\n",
                    f"WHERE COALESCE(NULLIF((CASE WHEN (NOT {APART_SQL}) THEN `half` ELSE 2.5e0 END), `score`)) IS NOT NULL",
                ),
                (
                    "an any that reads another constant",
                    "    from marked\n    where nullif(half if any(o.score == marked.plain for o in marked) else 2.5, score) is None\n    select age\n",
                    "WHERE COALESCE(NULLIF((CASE WHEN EXISTS (SELECT 1 FROM `marked` AS `_pietto_value_1` WHERE "
                    "(`_pietto_value_1`.`score` + 0) = (`marked`.`plain` + 0)) THEN `half`",
                ),
                (
                    "a constant that an any picks, in an on",
                    "    from users\n    let m = marked\n    left join m on users.email == m.email and "
                    f"nullif(m.half if {APART} else 2.5, m.score) is None\n    select age = users.age\n",
                    f"AND (COALESCE(NULLIF((CASE WHEN {APART_SQL} THEN `m`.`half` ELSE 2.5e0 END), `m`.`score`)) IS NULL)",
                ),
                (
                    "a constant that an any picks, in a condition",
                    f"    from marked\n    select age, a = 1 if nullif(half if {APART} else 2.5, score) is None else 2\n",
                    f"CASE WHEN (COALESCE(NULLIF((CASE WHEN {APART_SQL} THEN `half` ELSE 2.5e0 END), `score`)) IS NULL) THEN 1",
                ),
                (
                    "a constant that an any picks, in a key",
                    f"    from marked\n    let z = nullif(half if {APART} else 2.5, score) is None\n"
                    "    group by z\n    select z, n = count()\n    having n > 1\n",
                    f"GROUP BY\n    COALESCE(NULLIF((CASE WHEN {APART_SQL} THEN `half` ELSE 2.5e0 END), `score`)) IS NULL\n",
                ),
                (
                    "a constant that an any picks, in a qualify",
                    f"    from marked\n    let known = {APART}\n    select:\n        age\n        r = rank() window(order by age)\n"
                    "    qualify nullif(half if known else 2.5, score) is None\n",
                    f"COALESCE(NULLIF((CASE WHEN {APART_SQL} THEN `__pietto_qualify_0` ELSE 2.5e0 END), `__pietto_qualify_1`)) IS NULL",
                ),
                (
                    "unchanged: an any that reads the row",
                    "    from marked\n    where nullif(half if any(u.age == marked.age for u in users) else 2.5, score) is None\n    select age\n",
                    "`marked`.`age`) THEN `half` ELSE 2.5e0 END), `score`) IS NULL",
                ),
                (
                    "unchanged: a literal of the relation below",
                    "    from marked\n    where nullif(plain, score) is None\n    select age\n",
                    "WHERE NULLIF(`plain`, `score`) IS NULL",
                ),
                (
                    "unchanged: a column beside a constant",
                    "    from marked\n    where nullif(score + half, score) is None\n    select age\n",
                    "WHERE NULLIF((`score` + `half`), `score`) IS NULL",
                ),
                (
                    "unchanged: a Text constant",
                    "    from marked\n    where nullif(shout, email) is None\n    select age\n",
                    "WHERE NULLIF(`shout` COLLATE utf8mb4_0900_bin, `email` COLLATE utf8mb4_0900_bin) IS NULL",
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
            "COALESCE(NULLIF(`half`, `score`)) AS `a`",
            id="nullif: tested one relation further",
        ),
        # MySQL takes no hash index for a sorted one.
        pytest.param(
            COUNTS + "table sizes:\n    from counts\n    group by:\n        email\n"
            "    select:\n        email\n        size = count()\n",
            "    from known\n    let s = sizes\n    cross join s\n"
            "    select:\n        n = known.n\n        size = s.size\n",
            [],
            "FROM `counts`\nGROUP BY\n    `email` COLLATE utf8mb4_0900_bin,\n    COALESCE(`email`, `email`) COLLATE utf8mb4_0900_bin",
            id="groups of a relation that is looked up by the key",
        ),
        pytest.param(
            COUNTS + "table first:\n    from counts\n    select:\n        email\n"
            "    order by email desc\n    limit 1\n",
            "    from known\n    let f = first\n    cross join f\n"
            "    select:\n        n = known.n\n        email = f.email\n",
            [],
            "ORDER BY\n    COALESCE(`email`, `email`) COLLATE utf8mb4_0900_bin DESC\nLIMIT 1",
            id="top rows of such a relation",
        ),
        pytest.param(
            COUNTS,
            "    from users\n    let c = counts\n    inner join c on users.email == c.email\n"
            "    let d = counts\n    inner join d on c.email == d.email\n"
            "    select:\n        e = c.email\n        a = users.age\n"
            "    order by e desc, a\n    limit 1\n",
            [],
            "ORDER BY\n    COALESCE(`c`.`email`, `c`.`email`) COLLATE utf8mb4_0900_bin DESC,\n    `users`.`age` ASC",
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
            "GROUP BY\n    `c`.`email` COLLATE utf8mb4_0900_bin,\n    `users`.`age`,\n    COALESCE(`c`.`email`, `c`.`email`) COLLATE utf8mb4_0900_bin",
            id="top groups of such a relation beside a key of another table",
        ),
        pytest.param(
            COUNTS,
            "    from known\n    let c = counts\n    inner join c on known.n == c.n\n"
            "    let d = counts\n    inner join d on d.n < known.age\n"
            "    select:\n        email = d.email\n",
            [],
            "INNER JOIN `counts` AS `d` ON COALESCE(`d`.`n`, `d`.`n`) < `known`.`age`",
            id="a range of such a relation",
        ),
        pytest.param(
            COUNTS,
            "    from known\n    let c = counts\n    inner join c on known.n == c.n\n"
            "    let d = counts\n    inner join d on d.n == known.n and d.email is not None\n"
            "    select:\n        email = d.email\n",
            [],
            "AND (COALESCE(`d`.`email`, `d`.`email`) IS NOT NULL)",
            id="a test for None of such a relation",
        ),
        pytest.param(
            COUNTS,
            "    from known\n    let c = counts\n    inner join c on known.n == c.n\n"
            "    select:\n        n = known.n\n        other = any(x.n != 1 for x in counts)\n",
            [],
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
            "GROUP BY\n    `m`.`half` + 0,\n    `o`.`half` + 0",
            id="groups over two Float constants",
        ),
        pytest.param(
            HALVES,
            HALVED + "        a = count() window(partition by m.half)\n"
            "        b = count() window(partition by o.half)\n",
            ["other"],
            "COUNT(*) OVER (PARTITION BY `m`.`half` + 0) AS `a`,\n"
            "    COUNT(*) OVER (PARTITION BY `o`.`half` + 0) AS `b`",
            id="two windows over Float constants",
        ),
        pytest.param(
            HALVES,
            HALVED.replace("let o = other", "let o = one")
            + "        a = count() window(partition by m.half)\n"
            "        b = count() window(partition by o.half)\n",
            ["one"],
            "COUNT(*) OVER (PARTITION BY `o`.`half` + 0) AS `b`",
            id="two windows over a Float constant of one relation joined twice",
        ),
        pytest.param(
            HALVES.replace(
                "table other:\n    from users", "table other:\n    from one"
            ),
            HALVED + "        a = count() window(partition by m.half)\n"
            "    qualify count() window(partition by o.half) > 2\n",
            ["other"],
            "(PARTITION BY `m`.`half` + 0)",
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
            "    `by_a` AS (PARTITION BY `a` + 0),\n    `by_b` AS (PARTITION BY `b` + 0)",
            id="named windows over two such columns of one relation",
        ),
        pytest.param(
            HALVES,
            HALVED + "        a = users.age\n        b = o.half\n"
            "        n = count() window(partition by users.age order by m.half)\n",
            [],
            "OVER (PARTITION BY `users`.`age` ORDER BY `m`.`half` IS NULL, `m`.`half` ASC",
            id="unchanged: such a constant as an ORDER BY key of a window",
        ),
        pytest.param(
            HALVES,
            HALVED.replace("left", "inner")
            + "        a = count() window(partition by m.half)\n"
            "        b = count() window(partition by o.half)\n",
            [],
            "COUNT(*) OVER (PARTITION BY `o`.`half` + 0) AS `b`",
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
            "        b = max(users.age) window(partition by m.half, users.age)\n"
            "        c = o.half\n",
            [],
            "OVER (PARTITION BY `m`.`half` + 0, `users`.`age`)",
            id="unchanged: one such constant as the key of two windows",
        ),
        # One such column is one key wherever the query names it.
        pytest.param(
            LATER,
            "    from later\n    select:\n        email\n"
            "        n = count() window(partition by a)\n"
            "        m = max(age) window(partition by later.a)\n",
            [],
            "MAX(`age`) OVER (PARTITION BY `later`.`a` + 0)",
            id="unchanged: two windows over one such column of a relation",
        ),
        pytest.param(
            LATER,
            "    from later\n    group by a\n    select:\n        shown = a\n"
            "        n = count()\n        m = max(n) window(partition by shown)\n",
            [],
            "OVER (PARTITION BY ANY_VALUE(`a`) + 0) AS `m`",
            id="unchanged: groups and a window over one such column",
        ),
        pytest.param(
            LATER,
            SCORED_THRICE.replace("scored", "later")
            + "    select:\n        b = o.a\n        c = l.a\n"
            "        n = count() window(partition by m.a)\n"
            "        r = max(users.age) window(partition by m.a)\n",
            [],
            "MAX(`users`.`age`) OVER `__pietto_window` AS `r`",
            id="unchanged: two such windows of a query that reads the relation three times",
        ),
        *(
            pytest.param(
                RAISED.format(key),
                "    from raised\n    where up > 1.0 or up is None\n    select k, n\n",
                ["joined"],
                f"COUNT(*) OVER (PARTITION BY ({field} + 1.0e0) + 0) AS `n`",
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
                ("Float(-1.5)", "left", OTHERWISE, *KNOWN, ["later"]),
                (
                    "Float(1.0) + Float(0.5)",
                    "left",
                    "m.half + Float(users.age)",
                    *KNOWN,
                    ["later"],
                ),
                ("Float(-1.5)", "left", OTHERWISE, *LOW, ["later"]),
                ("Float(-1.5)", "left", OTHERWISE, *KNOWN_IN_ANY, ["later"]),
                ("-1.5", "left", "m.half", *KNOWN_IN_ANY, ["later"]),
                ("1.5", "left", "m.half", *EQUAL_IN_ANY, ["later"]),
                (
                    "Float(-1.5)",
                    "inner",
                    "nullif(m.half, Float(users.age))",
                    *KNOWN[:2],
                    "COALESCE(NULLIF(`m`.`half`, (CAST(`users`.`age` AS DOUBLE)))) AS `a`",
                    [],
                ),
                ("Float(1.5)", "left", OTHERWISE, *KNOWN, []),
                ("1.5", "left", "m.half", *KNOWN_IN_ANY, []),
                ("Float(-1.5)", "left", OTHERWISE, *SHOWN, []),
                ("Float(-1.5)", "inner", OTHERWISE, *KNOWN, []),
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
        pytest.param(
            SCORED,
            SCORED_THRICE + "    select:\n        b = o.score\n        c = l.score\n"
            "        n = count() window(partition by m.score)\n",
            [],
            "OVER (PARTITION BY `m`.`score` + 0) AS `n`",
            id="unchanged: a window over a Float default of a relation read three times",
        ),
        pytest.param(
            SCORED,
            SCORED_THRICE + "    group by m.score\n    select:\n        a = m.score\n"
            "        b = max(o.score)\n        c = max(l.score)\n        n = count()\n",
            [],
            "GROUP BY\n    `m`.`score` + 0",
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
    tmp_path: Path, before: str, body: str, limited: list[str], written: str
) -> None:
    """MySQL merges a CTE into its reader, where the CTE's columns are no columns any more,
    and hashes one that it keeps. Where it would then refuse the statement or return other
    rows than PostgreSQL, the SQL takes another form, and else the plain one."""
    run = cli_public.emit_sql(
        tmp_path,
        SOURCE + before + "query result:\n" + body,
        "mysql",
        "--format",
        "json",
    )

    assert run.code == 0, run.json
    sql = with_bare_names(without_alias_digest(run.json["artifacts"][-1]["sql"]))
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
_SCORES = "((`o`.`score` >= `users`.`score`) AND (`o`.`score` <= `users`.`score`)) AND ((`o`.`score` + 0) = (`users`.`score` + 0))"
_SUMS = "(`_pietto_value_1`.`score` + 0) = (`users`.`score` + 0)"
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
            "`.`score` = 0.0e0",
            "(`_pietto_value_1`.`score` >= 0.0e0) AND (`_pietto_value_1`.`score` <= 0.0e0)",
        ),
        # An Int column, which MySQL converts.
        (
            "    where score == age\n",
            "    order by users.age\n",
            f"`score` = {_AGE}",
            f"((`score` >= {_AGE}) AND (`score` <= {_AGE})) AND ((`score` + 0) = CAST((`age` + 0) AS DOUBLE))",
        ),
        # Any other value that reads a row.
        (
            "    where score == abs(score)\n",
            "    order by users.age\n",
            "`score` = ABS(`score`)",
            "(`score` + 0) = (ABS(`score`) + 0)",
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
    assert (" + 0)" in bare) == (plain == written)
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
        assert (sql.count(">= 0.0e0"), sql.count("= 0.0e0")) == (bounds, 2 + bounds)
        assert sql.count("`__pietto_qualify_0` + 0)") == 1


def test_the_order_of_the_tables_in_a_file_changes_no_comparison(
    tmp_path: Path,
) -> None:
    """MySQL compares `v` as the DOUBLE that `score * 1.5` is, through each table."""
    tables = [
        "table low:\n    from users\n    select:\n        age\n        v = score * 1.5\n",
        "table high:\n    from low\n    select:\n        age\n        v = low.v\n",
        "query result:\n    from high\n    inner join users on high.v == users.age\n"
        "    select r = users.age\n",
    ]
    written = []
    for order in (tables, tables[::-1]):
        run = cli_public.emit_sql(
            tmp_path, SCORED + "\n".join(order), "mysql", "--format", "json"
        )
        assert run.code == 0, run.json
        (sql,) = (
            item["sql"] for item in run.json["artifacts"] if item["name"] == "result"
        )
        written.append(sql)
    assert written[0] == written[1]
    assert "CAST(`users`.`age` AS DOUBLE)" in written[0]


def test_a_chain_of_lets_through_any_is_refused_with_its_cause_and_a_way(
    tmp_path: Path,
) -> None:
    # Each table is within PIE-S2328's limit; the second reads the first 256 times.
    def steps(rows: str) -> str:
        return "    from users\n    let a0 = age * 0.5\n" + "".join(
            f"    let a{i} = 1.5 if any(a{i - 1} < o.v < a{i - 1} + 5 for o in {rows}) else 2.5\n"
            for i in range(1, 9)
        )

    source = (
        f"{SCORED}table base:\n    from users\n    select v = age\n\n"
        f"table first:\n{steps('base')}    select v = a8\n\n"
        f"query q:\n{steps('first')}    select v = a8\n"
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")
    assert run.code == 1
    (refusal,) = run.json["diagnostics"]
    assert refusal["message"].endswith(
        "MySQL writes a relation, and a `let` with an `any(...)`, again for each read of it, "
        "which makes more than 30000 SELECTs of its SQL, a JOIN counting as ten; read each "
        "once at each step, compute a step in another table, or split the query"
    )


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


@pytest.mark.parametrize("read", (False, True))
@pytest.mark.parametrize(
    ("value", "limited"),
    [
        ("{}price", False),
        ("{}price * 2 + {}cost", False),
        ("{}price / 3", False),
        ("{}price % 3", False),
        ("round({}price, 1)", False),
        ("round({}price / 3, 1)", False),
        ("{}price / {}cost", True),
        ("{}price % {}cost", True),
        ("round({}price / {}cost, 1)", True),
        ('round({}price, 1, "half_even")', True),
        ('round({}price / 3, 1, "ceiling")', True),
        ("{}wide * {}wide", False),
        ("{}price / {}cost + 1", True),
    ],
)
def test_mysql_keeps_an_outer_join_under_a_decimal_whose_sql_is_a_case(
    tmp_path: Path, value: str, limited: bool, read: bool
) -> None:
    """The test of a zero divisor and a mode's added unit are a CASE, and the test of a value
    past its type reads the value once, in the condition itself and in a column of the relation."""
    column = f"        x = {value.replace('{}', '')}\n" if read else ""
    source = (
        SOURCE.replace(
            "    age: Int\n",
            "    age: Int\n    price: Decimal(10, 2) | None\n"
            "    cost: Decimal(10, 2)\n    wide: Decimal(20, 2)\n",
        )
        + f"{MARKED}        price\n        cost\n        wide\n{column}query result:\n{MARKS}"
        + f"    where {'m.x' if read else value.replace('{}', 'm.')} < 9\n"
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
            "{m}.`code` = ({u}.`age` + 0) AND (({m}.`code` = {u}.`age`) + 0)",
        ),
        ("m.code < users.age", "{m}.`code` < {u}.`age`"),
        ("m.code != 3", "{m}.`code` <> 3"),
        ("m.code != users.age", "(({m}.`code` <> {u}.`age`) + 0)"),
        ("not (m.code == 1.5)", "NOT ({m}.`code` = 1.5 AND (({m}.`code` = 1.5) + 0))"),
        (
            "m.code == 1.5 or m.age > 1",
            "({m}.`code` = 1.5 AND (({m}.`code` = 1.5) + 0)) OR ({m}.`age` > 1)",
        ),
        ("1.5 <= m.code <= 1.5", "{m}.`code` = 1.5 AND (({m}.`code` = 1.5) + 0)"),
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
            lets, uses = "", [f"window(order by age + {n})" for n in range(count)]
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
        items = "".join(f"        r{n} = rank() {use}\n" for n, use in enumerate(uses))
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
            ".`y` + 0) = (`a`.`x` + 0)",
        ),
        (
            "    let o = peaks\n    left join o on o.top == a.x\n    select a.id\n",
            "(`o`.`top` + 0) = (`a`.`x` + 0)",
        ),
        (
            "    let o = high\n    inner join o on o.id == a.id\n"
            "    where not same_value(o.top, a.x)\n    select a.id\n",
            "(`o`.`top` + 0) <=> (`a`.`x` + 0)",
        ),
        (
            "    let o = high\n    inner join o on o.id == a.id\n"
            "    select r = o.top in (a.x, 0.5)\n",
            "(`o`.`top` + 0) IN ((`a`.`x` + 0), 0.5e0)",
        ),
        # The derived table that holds the inputs before a RIGHT JOIN ends in a LIMIT.
        (
            "    let o = b\n    let p = b\n    let r = b\n    left join o on o.id == a.id\n"
            "    inner join p on p.id == a.id\n    right join r on r.x == a.x\n    select r.id\n",
            "ON (`r`.`x` + 0) = (`__pietto_chain`.`__pietto_chain_0` + 0)",
        ),
        # An Int column, which MySQL converts to the Float.
        (
            "    let o = high\n    inner join o on o.id == a.id\n"
            "    where o.top != a.id\n    select a.id\n",
            "(`o`.`top` + 0) <> CAST(`a`.`id` AS DOUBLE)",
        ),
        # The row outside an `any` beside a DOUBLE, which can be -0.0 itself.
        (
            "    where any(o.id == a.id and a.x == -Float(0) for o in b)\n    select id\n",
            "(`a`.`x` + 0) = ((-(CAST(0 AS DOUBLE))) + 0)",
        ),
        (
            "    where not any(o.id == a.id and Float(0) <= a.x <= Float(0) for o in b)\n"
            "    let p = b\n    inner join p on p.id == a.id\n    select a.id\n",
            "(`a`.`x` + 0) BETWEEN ((CAST(0 AS DOUBLE)) + 0) AND "
            "((CAST(0 AS DOUBLE)) + 0)",
        ),
        (
            "    where any(o.id == a.id and a.x == 0.0 for o in b)\n    select id\n",
            "(`a`.`x` + 0) = 0.0e0",
        ),
        # The value of a constant holds its sign.
        (
            "    where any(o.id == a.id and a.x == zero for o in b)\n    select id\n"
            "zero: Float = -0.0\n",
            "(`a`.`x` + 0) = ((-0.0e0) + 0)",
        ),
        # An `any` before a JOIN is one too, and casts a Decimal that it computes.
        *(
            (
                f"    where {test}(o.id * 0.5 == a.x for o in b)\n    let p = b\n"
                "    inner join p on p.id == a.id\n    select a.id\n",
                "CAST((`_pietto_any_1`.`id` * 0.5) AS DOUBLE) = (`a`.`x` + 0)",
            )
            for test in ("any", "not any")
        ),
        # So an Int and a Decimal of that row, but not those of the row that it tests.
        (
            "    where any(o.y == 0.5 and a.id == -Float(0) for o in b)\n    select id\n",
            "CAST(`a`.`id` AS DOUBLE) = ((-(CAST(0 AS DOUBLE))) + 0)",
        ),
        (
            "    where not any(o.id == a.id and same_value(a.cost, -Float(0)) for o in b)\n"
            "    let p = b\n    inner join p on p.id == a.id\n    select a.id\n",
            "CAST(`a`.`cost` AS DOUBLE) <=> ((-(CAST(0 AS DOUBLE))) + 0)",
        ),
        (
            "    where any(o.id == a.id and Float(0) <= a.cost <= Float(0) for o in b)\n"
            "    select id\n",
            "CAST(`a`.`cost` AS DOUBLE) BETWEEN ((CAST(0 AS DOUBLE)) + 0) AND "
            "((CAST(0 AS DOUBLE)) + 0)",
        ),
        (
            "    where any(o.id == a.id and o.cost == -Float(0) for o in b)\n    select id\n",
            ".`cost` AS DOUBLE) = (-(CAST(0 AS DOUBLE)))",
        ),
        (
            "    from high\n    where any(o.id == high.id and high.top == 0.5 for o in b)\n"
            "    select id\n",
            "(`high`.`top` + 0) = 0.5e0",
        ),
        (
            "    from high\n    where any(high.top <= 0.5 <= high.top for o in b)\n"
            "    select id\n",
            "0.5e0 BETWEEN (`high`.`top` + 0) AND (`high`.`top` + 0)",
        ),
        # A constant, also as both bounds of a range, but not for the rows of a source table.
        ("    where any(o.y == 0.5 for o in b)\n    select id\n", ".`y` = 0.5e0"),
        (
            "    where any(o.id == a.id and o.y == Float(0) for o in b)\n    select id\n",
            ".`y` = (CAST(0 AS DOUBLE))",
        ),
        ("    from high\n    where top == 0.5\n    select id\n", "(`top` + 0) = 0.5e0"),
        (
            "    from high\n    where top == -Float(0)\n    select id\n",
            "(`top` + 0) = ((-(CAST(0 AS DOUBLE))) + 0)",
        ),
        (
            "    where any(0.5 <= o.top <= 0.5 for o in high)\n    select id\n",
            ".`top` + 0) BETWEEN 0.5e0 AND 0.5e0",
        ),
        (
            "    select:\n        id\n"
            "        f = first_value(x) window(partition by id order by y, x)\n"
            "    qualify f == 0.5\n",
            "(`f` + 0) = 0.5e0",
        ),
    ],
)
def test_two_floats_compare_as_sums_with_zero_where_mysql_may_store_one(
    tmp_path: Path, body: str, compared: str
) -> None:
    """MySQL finds a Float in a temporary table in MEMORY by its bits, so -0.0 and 0.0
    are apart there; `x + 0` is 0.0 for both. Elsewhere it compares the columns."""
    body = body if body.startswith("    from") else "    from a\n" + body
    run = cli_public.emit_sql(tmp_path, FLOATS + body, "mysql", "--format", "json")

    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    assert compared in sql
    assert sql.count(" + 0)") == compared.count(" + 0)")


EVENTS = (
    "shape Event:\n    id: Int\n    a: Int\n    b: Int | None\n    c: Int | None\n"
    "    d: Decimal(12, 2)\n    x: Float\n    day: Date\n    at: Timestamp\n"
    "    big: Decimal(20, 0)\n    name: Text\n"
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
        ('"2038-01-01 00:00:00" <= at <= "2040-01-01 00:00:00"', "at", True),
        (
            '"2026-01-01 00:00:00" <= at <= "2038-01-01 00:00:00"'
            ' or at == "2020-01-01 00:00:00"',
            "at",
            True,
        ),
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
        # The collation of the column finds the keys of an equal text, and of no other test.
        ('name == "yes"', "b", True),
        ('"yes" == name and a > 1', "b", True),
        ('name in ("y", "n")', "b", True),
        ('name == "y" or name > "z"', "b", True),
        ('same_value(name, "yes")', "b", True),
        ('"yes" <= name <= "yes"', "b", True),
        ('not (name != "yes")', "b", True),
        ('name != "yes"', "b", False),
        ('name not in ("y", "n")', "b", False),
        ('"abc" <= name <= "abd"', "b", False),
        # In an OR, a text that a CHAR(1) column holds, or does not.
        ('name < "n" or name > "y"', "b", False),
        ('name < "" or name > "."', "b", False),
        ('name < "no" or name > "y"', "b", True),
        ('name < " " or name > "y"', "b", True),
        ('name < "\u00e9" or name > "y"', "b", True),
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


@pytest.mark.parametrize("column", ["a", "big"])
def test_mysql_reads_an_extreme_under_a_bound_with_two_signs(
    tmp_path: Path, column: str
) -> None:
    """With 3 and 4 in the index, MySQL gave 4 for the maximum up to -(-3.5)."""
    source = (
        EVENTS + "low: Decimal(5, 1) = -3.5\n"
        f"query q:\n    from events\n    where {column} <= -low\n"
        f"    select top = max({column})\n"
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")
    assert run.code == 0, run.json
    assert f"MAX(COALESCE(`{column}`))" in run.json["artifacts"][0]["sql"]


def test_mysql_an_unqualified_decimal_can_be_an_integer_column(tmp_path: Path) -> None:
    source = (
        EVENTS.replace("Decimal(20, 0)", "Decimal")
        + "query q:\n    from events\n    where big == -0.5\n    select id\n"
        "query r:\n    from events\n    where 0 <= big <= 2.5\n    select top = max(big)\n"
        "query s:\n    from events\n    left join others on others.big == 2.5\n"
        "    select id = events.id, other = others.id\n"
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")
    assert run.code == 0, run.json
    match, extreme, joined = (item["sql"] for item in run.json["artifacts"])
    assert "`big` <= CAST(" in match and "`big` >= CAST(" in match
    assert "MAX(COALESCE(`big`))" in extreme
    assert "`others`.`big` <= 2.5 AND `others`.`big` >= 2.5" in joined


@pytest.mark.parametrize(
    ("condition", "rounded"),
    [
        ("0 <= b <= 4.5", True),
        ("not (4.4 <= b <= 9)", True),
        ("b <= abs(-4.5)", True),
        ('at <= "2024-01-05 00:00:00.5"', True),
        ('"2024-01-05 00:00:00.4" <= at and a == 1', True),
        ('name < "b "', True),
        # The collation of the column finds an equal text, which can be 'B' for 'b'.
        ('name == "b"', True),
        ('name in ("b",) and a != 1', True),
        ('not (a == 1 or name != "b")', True),
        # Under OR too: MySQL leaves out a side that it finds false before it reads a row, as over a column
        # that is NOT NULL or UNSIGNED.
        ('name == "b" or b is None', True),
        ('b < 0 or name == "b"', True),
        ('not (name != "b" and (b is not None or a == 1))', True),
        ('name == "b" or any(o.id == 1 for o in others)', True),
        ('not (name != "b" and any(o.a > 1 for o in others))', True),
        ('name == "b" or coalesce(b is None, False)', True),
        ('name == "b" or (name == "c" and name == "d")', True),
        # An OR that stays gives MySQL no lookup, so the COALESCE costs nothing.
        ('name == "b" or name == "c"', True),
        ("b <= (4.5 if any(o.id == 1 for o in others) else 0.5)", True),
        ("at > now()", True),
        ("day <= now()", True),
        ("add_months(now(), -1) <= at", True),
        ('at >= date_trunc("day", now()) + milliseconds(1)', True),
        ('at < date_bin(microseconds(7), date_trunc("day", now()))', True),
        # The SQL has the number in a CAST.
        ("b > -0.4", True),
        # A Decimal without places can be a BIGINT UNSIGNED.
        ("0 <= big <= 4.5", True),
        ("big <= abs(-4.5)", True),
        ("big >= -0.4", True),
        ("big <= 4.5", False),
        ("0 <= big <= 4.0", False),
        # Of a FLOAT column, 4.1 and each computed number.
        ("x < 4.1", True),
        ("not (x == -4.1)", True),
        ("0.0 <= x <= 25.1", True),
        ("x < (4.1 if any(o.id == 1 for o in others) else 0.5)", True),
        # MySQL knows a column that a condition makes equal to a constant.
        ("a == 1 and b <= a + 3.5", True),
        ("x < a + 3.1 and a in (1)", True),
        ("a <= c <= a and b > c / 2.0 and a == 1", True),
        ("a > 1 and b <= a + 3.5", False),
        ("a == 1 and b <= a + 3", False),
        # It looks up by no value of another row.
        ("any(o.d >= events.b for o in others)", False),
        ("b <= (4.5 if any(o.id == events.id for o in others) else 0.5)", False),
        # A time without a fraction.
        ('at >= date_trunc("day", now())', False),
        ("day == date_of(now())", False),
        ('at > date_trunc("day", now()) - days(7)', False),
        # MySQL works out a literal beside an INT, and holds each other one.
        ("b <= 4.5", False),
        ("0 <= b <= 4.0", False),
        ("0 <= b <= 9000000000", False),
        ("0.5 <= d <= 0.045", False),
        ("0.0 <= x <= 25.5", False),
        ("-1 <= x < +4.5", False),
        ('"2024-01-05 00:00:00" <= at', False),
        # It looks no list up, nor a text by another test than an equality.
        ('name in ("b", "c")', False),
        ('name != "b"', False),
        ('name != "b" or a == 1', False),
        ('name < " b"', False),
        ('name like "b"', False),
        ('any(o.name == "b" for o in others)', False),
    ],
)
def test_mysql_reads_an_extreme_without_groups_from_the_rows_where_it_rounds_a_key(
    tmp_path: Path, condition: str, rounded: bool
) -> None:
    """MySQL looks a MIN or MAX without GROUP BY up in an index and tests no condition on the row
    that it finds, beside other aggregates and over an outer or a cross JOIN too. A range up to
    4.5 over an INT gave none at all."""
    extremes = "low = min({0}b), high = max({0}at)"
    outputs = f"{extremes}, total = sum({{0}}a), n = count_distinct({{0}}a)"
    kept = f"table kept:\n    from events\n    where {condition}\n    select id, a, b, at\n"
    joined = kept + "query result:\n    from {}\n    {} {} on others.id == kept.id\n"
    texts = [
        f"query result:\n    from events\n    where {condition}\n    select {outputs.format('')}\n",
        f"{kept}query result:\n    from kept\n    select {outputs.format('')}\n",
        joined.format("kept", "left join", "others")
        + f"    select {outputs.format('kept.')}\n",
        joined.format("others", "right join", "kept")
        + f"    select {outputs.format('kept.')}\n",
        f"{kept}query result:\n    from others\n    cross join kept\n"
        f"    select {extremes.format('kept.')}\n",
    ]
    for number, text in enumerate(texts):
        source = EVENTS.replace("name: Text\n", "name: Text\n    key = unique(id)\n")
        run = cli_public.emit_sql(tmp_path, source + text, "mysql", "--format", "json")
        assert run.code == 0, run.json
        sql = run.json["artifacts"][-1]["sql"].replace("`kept`.", "")
        forms = ("MIN(COALESCE(`b`))", "MAX(COALESCE(`at`))", "MIN(`b`)", "MAX(`at`)")
        found = [form in sql for form in forms]
        assert found == [rounded] * 2 + [not rounded] * 2, number
        assert ("COUNT(DISTINCT `a`)" in sql) == (number < 4)


@pytest.mark.parametrize(
    ("constant", "condition", "rounded"),
    [
        ("now()", "events.at > one.v", True),
        ("add_months(now(), 1)", "events.day <= one.v", True),
        ("4.5", "0 <= events.b <= one.v", True),
        ("coalesce(None, 4.5)", "events.b <= one.v", True),
        ("4.5", "one.v + 0.1 > events.b", True),
        ("4.1", "events.x < one.v", True),
        ("4.5 if any(o.id == 1 for o in others) else 0.5", "events.b <= one.v", True),
        ("d", "0 <= events.b <= one.v and one.v == 4.5", True),
        ("d", "events.b <= one.v and one.v == 4.5", False),
        ("4.5", "events.b <= one.v", False),
        ("4.0", "0 <= events.b <= one.v", False),
        ('date_trunc("day", now())', "events.at > one.v", False),
        # A column of the other table.
        ("d", "events.b <= one.v", False),
        ("at", "events.at > one.v", False),
    ],
)
def test_mysql_reads_an_extreme_from_the_rows_beside_a_constant_of_another_relation(
    tmp_path: Path, constant: str, condition: str, rounded: bool
) -> None:
    """MySQL merges the relation and knows its column as the constant, so `min(starts)` where
    `starts > clock.at` could miss the next start."""
    one = f"table one:\n    from others\n    where id == 1\n    select v = {constant}\n"
    extremes = "    select low = min(events.b), high = max(events.at)\n"
    texts = [
        f"{one}query result:\n    from events\n    cross join one\n    where {condition}\n",
        f"{one}query result:\n    from one\n    inner join events on {condition}\n",
        one.replace("table one", "table first")
        + "table one:\n    from first\n    select v\n"
        + f"query result:\n    from events\n    cross join one\n    where {condition}\n",
    ]
    for number, text in enumerate(texts):
        run = cli_public.emit_sql(
            tmp_path, EVENTS + text + extremes, "mysql", "--format", "json"
        )
        assert run.code == 0, run.json
        sql = run.json["artifacts"][-1]["sql"].replace("`events`.", "")
        forms = ("MIN(COALESCE(`b`))", "MAX(COALESCE(`at`))", "MIN(`b`)", "MAX(`at`)")
        found = [form in sql for form in forms]
        assert found == [rounded] * 2 + [not rounded] * 2, number


@pytest.mark.parametrize(
    ("condition", "rounded"),
    [
        ('name == "b "', True),
        ('name < "2024-01-05 00:00:00.5"', True),
        ("4.1 > name", True),
        ('name == "1.5"', True),
        ('name != "1.5"', False),
        ("name <= 4", False),
    ],
)
def test_mysql_reads_an_extreme_from_the_rows_beside_a_field_of_no_stated_type(
    tmp_path: Path, condition: str, rounded: bool
) -> None:
    source = EVENTS.replace("name: Text\n", "name: Any\n")
    text = f"query result:\n    from events\n    where {condition}\n    select high = max(b)\n"
    run = cli_public.emit_sql(tmp_path, source + text, "mysql", "--format", "json")
    assert run.code == 0, run.json
    assert ("MAX(COALESCE(`b`))" in run.json["artifacts"][-1]["sql"]) == rounded


@pytest.mark.parametrize(
    ("labels", "rounded"),
    [
        (["open", "Open"], True),
        (["open", "closed"], False),
    ],
)
def test_mysql_finds_another_label_only_where_a_collation_takes_two_for_one(
    tmp_path: Path, labels: list[str], rounded: bool
) -> None:
    """A VARCHAR of the server's default collation can hold the labels of the enum."""
    source = "enum State:\n" + "".join(f"    {label}\n" for label in labels) + EVENTS
    text = (
        'query result:\n    from events\n    where name == "open"\n'
        "    select high = max(b)\n"
        'query grouped:\n    from events\n    where name in ("open",)\n'
        "    group by a\n    select a, high = max(b)\n"
    )
    run = cli_public.emit_sql(
        tmp_path,
        source.replace("name: Text\n", "name: State\n") + text,
        "mysql",
        "--format",
        "json",
    )
    assert run.code == 0, run.json
    for artifact in run.json["artifacts"]:
        assert ("MAX(COALESCE(`b`))" in artifact["sql"]) == rounded


@pytest.mark.parametrize(
    ("join", "test", "coalesced"),
    [
        # MySQL knows `events.day` and writes it into the ON, which then links no column.
        (
            "inner join others on others.day <= events.day",
            'events.name == "b" and events.day == "2024-01-02"',
            True,
        ),
        (
            'inner join others on others.a == events.a and events.name == "b"',
            "others.a == 1",
            True,
        ),
        ("cross join others", 'events.name == "b"', True),
        ("left join others on others.a == events.a", 'events.name == "b"', True),
        # The JOIN keeps the rows that the text does not find.
        (
            'left join others on others.a == events.a and events.name == "b"',
            "events.a == 1",
            False,
        ),
        (
            "inner join others on others.a == events.a",
            'events.name != "b" and events.a == 1',
            False,
        ),
    ],
)
def test_mysql_reads_an_extreme_from_the_rows_of_a_join_beside_an_equal_text(
    tmp_path: Path, join: str, test: str, coalesced: bool
) -> None:
    text = (
        f"table joined:\n    from events\n    {join}\n    where {test}\n    select events.b\n"
        f"query direct:\n    from events\n    {join}\n    where {test}\n"
        "    select high = max(events.b)\n"
        "query merged:\n    from joined\n    select high = max(b)\n"
    )
    run = cli_public.emit_sql(tmp_path, EVENTS + text, "mysql", "--format", "json")
    assert run.code == 0, run.json
    for artifact in run.json["artifacts"][-2:]:
        assert ("MAX(COALESCE(" in artifact["sql"]) == coalesced


@pytest.mark.parametrize(
    ("joins", "column", "test", "coalesced"),
    [
        # MySQL makes an inner JOIN of an outer one by a test that fails without its row.
        ("left join others on {}", "others.id", "other is not None", True),
        ("left join others on {}", "others.id", "not (other is None)", True),
        ("left join others on {}", "others.id", "other > 5 or other == 1", True),
        # By way of a second JOIN, and of one of two inputs that a RIGHT JOIN leaves out.
        (
            "left join others on {}\n    left join more on more.id == others.id",
            "more.id",
            "other is not None",
            True,
        ),
        (
            "inner join others on others.a > 0\n    right join more on {}",
            "others.id",
            "other is not None",
            True,
        ),
        # These keep the rows that the text does not find.
        ("left join others on {}", "others.id", "other is None", False),
        ("left join others on {}", "events.a", "other is not None", False),
        (
            "left join others on {}\n    left join more on more.id == events.id",
            "more.id",
            "other is not None",
            False,
        ),
        (
            "inner join others on others.a > events.a\n    right join more on {}",
            "more.id",
            "other is not None",
            False,
        ),
    ],
)
def test_mysql_reads_an_extreme_from_the_rows_where_a_test_drops_those_without_a_match(
    tmp_path: Path, joins: str, column: str, test: str, coalesced: bool
) -> None:
    """The test can stand beside the JOIN or in a reader of its rows."""
    joined = joins.format('events.name == "b"')
    rows = f"    from events\n    let more = others\n    {joined}\n"
    text = (
        f"table rows:\n{rows}    select b = events.b, other = {column}\n"
        "table read:\n    from rows\n    select b, other\n"
        f"query direct:\n{rows}    let other = {column}\n    where {test}\n"
        "    select high = max(events.b)\n"
        f"query merged:\n    from rows\n    where {test}\n    select high = max(b)\n"
        f"query twice:\n    from others\n    inner join read on {test.replace('other', 'read.other')}\n"
        "    select high = max(read.b)\n"
    )
    run = cli_public.emit_sql(tmp_path, EVENTS + text, "mysql", "--format", "json")
    assert run.code == 0, run.json
    for artifact in run.json["artifacts"][-3:]:
        assert ("MAX(COALESCE(" in artifact["sql"]) == coalesced, artifact["name"]


def test_mysql_reads_a_text_key_beside_an_equal_text_without_a_coalesce(
    tmp_path: Path,
) -> None:
    """The COLLATE of the key keeps MySQL from the keys of an index."""
    text = (
        'query result:\n    from events\n    where name == "yes"\n    group by name\n'
        "    select name, high = max(b)\n"
        'query counted:\n    from events\n    where name == "yes"\n    group by a\n'
        "    select a, names = count_distinct(name), high = max(b)\n"
    )
    run = cli_public.emit_sql(tmp_path, EVENTS + text, "mysql", "--format", "json")
    assert run.code == 0, run.json
    for artifact in run.json["artifacts"]:
        assert "MAX(`b`)" in artifact["sql"]


@pytest.mark.parametrize(("equal", "rounded"), [("one == 1", True), ("one > 1", False)])
def test_mysql_reads_an_extreme_from_the_rows_where_a_later_condition_makes_a_constant(
    tmp_path: Path, equal: str, rounded: bool
) -> None:
    text = (
        "table kept:\n    from events\n    where b <= a + 3.5\n    select one = a, b\n"
        f"query result:\n    from kept\n    where {equal}\n    select high = max(b)\n"
    )
    run = cli_public.emit_sql(tmp_path, EVENTS + text, "mysql", "--format", "json")
    assert run.code == 0, run.json
    assert ("MAX(COALESCE(`b`))" in run.json["artifacts"][-1]["sql"]) == rounded


@pytest.mark.parametrize(
    ("select", "written"),
    [
        (
            "select distinct:\n        b\n        key = id\n    order by key desc, b",
            "SELECT `b` AS `b`, `id` AS `key` FROM `app`.`events` GROUP BY `id`, `b`"
            " ORDER BY `id` DESC, `b` IS NULL, `b` ASC",
        ),
        # No key, one that can be None, and one of two whose other field is not selected.
        *(
            (
                f"select distinct {other}, a\n    order by a",
                f"SELECT `{other}`, `a` FROM ( SELECT DISTINCT `{other}` AS `{other}`, `a` AS `a`"
                " FROM `app`.`events` ORDER BY `a` ASC ) AS `__pietto_order` ORDER BY `a` ASC",
            )
            for other in ("b", "c", "day")
        ),
        (
            "select distinct:\n        b\n        key = id\n    order by key desc, b\n    limit 5",
            "SELECT `b`, `key` FROM ( SELECT DISTINCT `b` AS `b`, `id` AS `key` FROM `app`.`events`"
            " ORDER BY `id` DESC, `b` IS NULL, `b` ASC LIMIT 5 ) AS `__pietto_order`"
            " ORDER BY `key` DESC, `b` IS NULL, `b` ASC",
        ),
        (
            "select distinct:\n        k = a\n        K = id\n    order by K, k\n    limit 5",
            "SELECT `__pietto_order_0` AS `k`, `__pietto_order_1` AS `K` FROM ( SELECT DISTINCT"
            " `a` AS `__pietto_order_0`, `id` AS `__pietto_order_1` FROM `app`.`events`"
            " ORDER BY `id` ASC, `a` ASC LIMIT 5 ) AS `__pietto_order`"
            " ORDER BY `__pietto_order_1` ASC, `__pietto_order_0` ASC",
        ),
        (
            f"select distinct:\n        {'n' * 65} = day\n    order by {'n' * 65} desc",
            f"SELECT `__pietto_order_0` AS `{'n' * 65}` FROM ( SELECT DISTINCT"
            " `day` AS `__pietto_order_0` FROM `app`.`events` ORDER BY `day` DESC )"
            " AS `__pietto_order`"
            " ORDER BY `__pietto_order_0` DESC",
        ),
        (
            "select distinct a",
            "SELECT DISTINCT `a` AS `a` FROM `app`.`events`",
        ),
    ],
)
def test_mysql_sorts_distinct_rows_of_a_file_after_it_has_them(
    tmp_path: Path, select: str, written: str
) -> None:
    """A source can be a view with a JOIN, whose DISTINCT rows MySQL reads in the order of an
    index and returns in that of a temporary table once it is on disk. The outer SELECT gives
    the names that a derived table cannot have."""
    keys = "    key = unique(id)\n    other = unique(c)\n    third = unique(day, at)\n"
    source = EVENTS.replace("    name: Text\n", "    name: Text\n" + keys)
    text = f"query result:\n    from events\n    {select}\n"
    run = cli_public.emit_sql(tmp_path, source + text, "mysql", "--format", "json")
    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    assert " ".join(re.sub(r"/\*.*?\*/", "", sql).split()) == written


@pytest.mark.parametrize(
    ("relation", "coalesced"),
    [
        pytest.param(
            "    select:\n        a\n        b\n        f = b <= 5\n", True, id="a flag"
        ),
        pytest.param(
            "    select:\n        a\n        b\n        f = b <= 5\n"
            "    order by a, b, f\n    limit 9\n",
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


@pytest.mark.parametrize("reads", (2, 3, 7))
@pytest.mark.parametrize(
    ("kept", "column", "named"),
    [
        pytest.param(
            "    select:\n        age\n    order by age\n    limit 3\n",
            "age",
            True,
            id="tied limit",
        ),
        pytest.param(
            "    select:\n        age\n        r = rank() window(order by age)\n",
            "age",
            True,
            id="window",
        ),
        pytest.param(
            "    group by:\n        age\n    select:\n        age\n        n = count()\n",
            "age",
            True,
            id="group",
        ),
        pytest.param("    select:\n        n = count()\n", "n", False, id="one row"),
        pytest.param("    select:\n        age\n", "age", False, id="merged"),
    ],
)
def test_mysql_keeps_the_rows_of_a_relation_that_it_reads_more_than_once(
    tmp_path: Path, kept: str, column: str, named: bool, reads: int
) -> None:
    """Both arms of MySQL's FULL JOIN read the CTE of the other relation. MySQL keeps a
    CTE that it cannot merge in one temporary table for the statement, and 8.4.12 loses
    rows of the later reads of its bare name once that table leaves memory: each read is a
    SELECT of all its rows. A CTE of one row or one that MySQL merges is read by its bare
    name."""
    more = "".join(
        f"    let j{n} = kept\n    left join j{n} on j{n}.{column} == users.age\n"
        for n in range(reads - 2)
    )
    source = (
        f"{SOURCE}table kept:\n    from users\n{kept}query result:\n    from users\n"
        f"    let k = kept\n    full join k on k.{column} == users.age\n{more}"
        f"    select:\n        a = users.age\n        b = k.{column}\n"
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    whole = "(\nSELECT *\nFROM `kept`\nLIMIT 18446744073709551615\n)"
    assert sql.count(whole) == (reads if named else 0)
    # The definition is the only copy of its SQL.
    body = sql.split("`kept` AS (\n", 1)[1].split("\n)", 1)[0]
    assert sql.count(f"(\n{body}\n)") == 1
    assert sql.count("FROM `kept`") + sql.count("JOIN `kept`") == reads


_LIMITED = "    select:\n        age\n    order by age\n    limit 3\n"
_GROUPED = "    group by:\n        age\n    select:\n        age\n        n = count()\n"


@pytest.mark.parametrize("kept", (_LIMITED, _GROUPED), ids=("limited", "grouped"))
@pytest.mark.parametrize("join", ("left", "full"))
@pytest.mark.parametrize("others", (1, 2, 3))
def test_mysql_tells_a_relation_from_the_database_of_its_name(
    tmp_path: Path, kept: str, join: str, others: int
) -> None:
    """The source is a table of the database `app`: its reads are none of a relation that
    has the name `app` too, which gets the SQL that any other name gets."""
    joins = "".join(
        f"    let u{n} = users\n    left join u{n} on u{n}.age == KEPT.age\n"
        for n in range(others)
    )
    source = (
        f"{SOURCE}table KEPT:\n    from users\n{kept}query result:\n    from users\n"
        f"    let k = KEPT\n    {join} join k on k.age == users.age\n"
        f"    select:\n        a = users.age\n        b = k.age\n"
        f"query other:\n    from KEPT\n{joins}    select:\n        a = KEPT.age\n"
        + "".join(f"        b{n} = u{n}.age\n" for n in range(others))
    )

    def statements(name: str) -> list[str]:
        run = cli_public.emit_sql(
            tmp_path, source.replace("KEPT", name), "mysql", "--format", "json"
        )
        assert run.code == 0, run.json
        texts = [item["sql"] for item in run.json["artifacts"]]
        return [
            text.replace("`app`.`users`", "?").replace(f"`{name}`", "`kept`")
            for text in texts
        ]

    assert statements("app") == statements("kept")


@pytest.mark.parametrize("read", ("relation", "any"))
def test_mysql_reads_a_relation_by_its_name_where_it_renders_a_statement_again(
    tmp_path: Path, read: str
) -> None:
    """A relation with an outer JOIN and another one that an outer JOIN reads is stored,
    which the emitter learns from the reader and then starts again: this statement still
    reads the relation with a limit twice by its name."""
    source = (
        f"{SOURCE}table marked:\n    from users\n    let u = users\n"
        "    left join u on u.age == users.age\n    let v = users\n"
        "    inner join v on v.age == users.age\n"
        "    select:\n        age = users.age\n        shown = u.age\n"
        f"table kept:\n    from users\n{_LIMITED}query result:\n    from kept\n"
        "    let k = kept\n    left join k on k.age == kept.age\n"
    )
    source += (
        "    let m = marked\n    left join m on m.age == kept.age\n"
        "    select:\n        a = kept.age\n        b = m.shown\n"
        if read == "relation"
        else "    where any(m.shown == kept.age for m in marked)\n"
        "    select:\n        a = kept.age\n        b = k.age\n"
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    marked = sql.split("`marked` AS (\n", 1)[1].split("\n)", 1)[0]
    assert marked.endswith(EVERY_ROW[1:-2])
    assert sql.count("(\nSELECT *\nFROM `kept`\n") == 2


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
    messages = [refusal["message"] for refusal in run.json["diagnostics"]]
    assert "RelationIR: s10. MySQL parses a relation again" in messages[0]
    assert any("makes more than 30000 SELECTs of its SQL" in text for text in messages)


@pytest.mark.parametrize(("join", "named"), (("full", 2), ("inner", 0)))
def test_mysql_keeps_a_relation_whose_any_reads_a_constant_through_a_full_join(
    tmp_path: Path, join: str, named: int
) -> None:
    """MySQL reads a field that the derived table of a FULL JOIN holds as a column of
    that table, also a constant such as `one = 1` of the relation that it reads, so it
    keeps a relation whose `any` reads one in a temporary table: each of two reads selects
    all its rows. Through another JOIN the field stays a constant, and MySQL merges the
    relation, which is read by its bare name."""
    source = (
        f"{SOURCE}table ones:\n    from users\n    select:\n        age\n        one = 1\n"
        "table flagged:\n    from users\n    let o = ones\n"
        f"    {join} join o on users.age == o.age\n"
        "    select:\n        age = users.age\n"
        "        seen = any(o.one == u.age for u in users)\n"
        "query result:\n    from users\n    let f = flagged\n"
        "    full join f on f.age == users.age\n"
        "    select:\n        a = users.age\n        b = f.age\n"
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    body = sql.split("`flagged` AS (\n", 1)[1].split("\n)\nSELECT /*+", 1)[0]
    assert ("`__pietto_full`.`__pietto_full_1` = " in body) == (join == "full")
    assert (
        sql.count("(\nSELECT *\nFROM `flagged`\nLIMIT 18446744073709551615\n)") == named
    )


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


@pytest.mark.parametrize(
    ("test", "expected"),
    [
        ("p.id == links.a", "`_pietto_value_1`.`id` = COALESCE(`links`.`a`)"),
        ("links.a == p.id", "COALESCE(`links`.`a`) = `_pietto_value_1`.`id`"),
        ("p.id == links.id", "`_pietto_value_1`.`id` = `links`.`id`"),
        ("p.id == links.b", "`_pietto_value_1`.`id` = `links`.`b`"),
        ("p.id == links.a or p.id == 1", "`_pietto_value_1`.`id` = `links`.`a`"),
    ],
)
def test_mysql_keeps_the_two_lookups_of_a_group_separate(
    tmp_path: Path, test: str, expected: str
) -> None:
    """The inner ANY can use the part index without supplying the group lookup."""
    sources = "".join(
        f'source {name}: Row = mysql.table("app.{name}")\n'
        for name in ("parts", "data", "links")
    )
    groups = (
        "table counts:\n    from data\n    group by a, b\n"
        "    select a, b, n = count()\n"
    )
    eligible = (
        "table eligible:\n    from links\n    let c = counts\n"
        "    inner join c on links.a == c.a and links.b == c.b\n"
        f"    where any(({test}) and p.b >= 1 for p in parts) and links.id * 2 > c.n\n"
        "    select b = links.b\n"
    )
    reader = (
        "query q:\n    from rows\n    where any(e.b == rows.id for e in eligible)\n"
        "    select id\n"
    )
    sql = _read(tmp_path, sources + groups + eligible + reader)
    assert expected in sql
    assert "(`links`.`a` = `c`.`a`) AND (`links`.`b` = `c`.`b`)" in sql
    if "COALESCE" in expected:
        assert "materialization=off" in sql
        alone = eligible.replace("table eligible:", "query q:")
        ungrouped = "table counts:\n    from data\n    select a, b, n = id\n"
        for body in (groups + alone, ungrouped + eligible + reader):
            assert "COALESCE(`links`.`a`)" not in _read(tmp_path, sources + body)


def test_mysql_checks_a_wide_integer_product_before_sorting(tmp_path: Path) -> None:
    totals = (
        "table g:\n    from rows\n    group by b\n"
        "    select b, k = sum(id * 9000000000000000)\n"
    )
    product = "query q:\n    from g\n    select b, v = k * k * k * k\n"
    check = "RETURNING DECIMAL(65, 0) ERROR ON ERROR"
    ordered = _read(tmp_path, totals + product + "    order by v, b\n    limit 1\n")
    assert check in ordered
    assert check not in _read(tmp_path, totals + product)
    # Even an unshared window makes this a materialized projection.
    windowed = product.rstrip() + ", n = count() window(partition by b)\n"
    assert check in _read(tmp_path, totals + windowed)
    assert check not in _read(
        tmp_path,
        totals + "query q:\n    from g\n    select v = k * 2\n    order by v\n",
    )


@pytest.mark.parametrize(
    "value",
    [
        "k * k * k * k",
        "abs(k * k * k * k)",
        "-(k * k * k * k)",
        "(k * k * k * k) % (k * k * k * k + 1)",
    ],
)
def test_mysql_checks_the_stored_product_but_keeps_a_plain_result(
    tmp_path: Path, value: str
) -> None:
    totals = "table g:\n    from rows\n    group by b\n    select b, k = sum(a)\n"
    output = f"    from g\n    select b, v = {value}\n"
    check = "RETURNING DECIMAL(65, 0) ERROR ON ERROR"
    assert check not in _read(tmp_path, totals + "query q:\n" + output)
    sql = _read(
        tmp_path,
        totals
        + "table h:\n"
        + output
        + "query q:\n    from h\n    group by v\n    select v, n = count()\n",
    )
    assert check in sql


@pytest.mark.parametrize(
    "body",
    [
        "    group by b\n    select b, v = sum(k * k)\n",
        "    select:\n        b\n        v = sum(k * k) window(order by b)\n",
    ],
)
def test_mysql_adds_both_parts_before_testing_a_wide_integer_sum(
    tmp_path: Path, body: str
) -> None:
    totals = "table g:\n    from rows\n    group by b\n    select b, k = sum(a)\n"
    query = totals + "query q:\n    from g\n"
    sql = _read(tmp_path, query + body)
    assert "SUM(CAST(TRUNCATE(" in sql
    assert " % 100000000000000000000000000000000)" in sql
    assert "RETURNING DECIMAL(65, 0) ERROR ON ERROR" in sql
    assert "TRUNCATE" not in _read(tmp_path, query + body.replace("k * k", "k"))


def _guard(sql: str) -> str:
    """The guard around the output `v` of `g`: its tests and its values."""
    form = r"^    (?:CAST\()?(?:CASE WHEN (.*) ELSE NULL END|IF\((.*)\)).* AS `v`"
    ((case, choice),) = re.findall(form, sql, re.MULTILINE)
    return case or choice


@pytest.mark.parametrize(
    ("value", "fails"),
    [("a / b", True), ("a % b", True), ("x / x", True), ("x * x", True)]
    + [("coalesce(a / b, 0)", True), ("a / b + a", True)]
    + [('len(lpad(k, b, "0"))', True), ("year(add_months(d, b))", True)]
    + [("a / c", True), ("c % b", True), ("round(c / b, 2)", True), ("c / 3", False)]
    + [('year(date_trunc("week", d))', True), ('year(date_trunc("quarter", d))', False)]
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
        # A Float is compared with a Float.
        bound = "5.0e0" if "x" in value else "5"
        assert sql == plain.replace("WHERE `id` > 5", f"WHERE `v` > {bound}")


@pytest.mark.parametrize("join", ("", "    left join o on o.id == g.id\n"))
@pytest.mark.parametrize(
    "value",
    ('date_trunc("week", d)', "add_months(d, b)", "a / b", "a % b", "c / b")
    # The output converts these to the type of a Decimal, and so does the key.
    + ("c % b", "c / b + 1", "-(c / b)", "coalesce(c / b, 0)")
    + ("(c / b if a > 1 else None)",),
)
@pytest.mark.parametrize(
    ("relations", "key"),
    [
        ("table g:\n    from rows\n    let v = {}\n    where p\n    select id, v", "v"),
        ("table g:\n    from rows\n    where p\n    select id, v = {}", "{}"),
        # The value is a column of a relation below, also by a second name.
        (
            "table f:\n    from rows\n    select id, a, p, v = {}\n"
            "table f2:\n    from f\n    select id, a, p, v, w = v\n"
            "table g:\n    from f2\n    where p\n    select id, v",
            "w",
        ),
    ],
)
def test_mysql_writes_the_partition_key_as_the_output_that_a_reader_tests(
    tmp_path: Path, relations: str, key: str, value: str, join: str
) -> None:
    """MySQL tests a reader's condition below a window where the output has the SQL of a key."""
    key = key.format(value)
    sql = _read(
        tmp_path,
        relations.format(value)
        + f", n = count() window(partition by a, {key}), m = max(a) window(partition by {key})\n"
        + f"table q:\n    from g\n{'    let o = rows' + chr(10) if join else ''}{join}"
        "    where g.v is not None\n    select g.id, g.n, g.m\n",
    )
    body = sql.split("`g` AS (\n", 1)[1].split("\n)", 1)[0]
    (shown,) = re.findall(r"^    (.*) AS `v`,$", body, re.MULTILINE)
    assert re.match(
        r"(CAST\()?" + (r"IF\(`p`" if join else "CASE WHEN `p` THEN "), shown
    )
    body = body.replace(f"({shown})", shown).replace("CAST((", "CAST(")
    body = body.replace(") AS DECIMAL(", " AS DECIMAL(")
    shown = shown.replace("CAST((", "CAST(").replace(") AS DECIMAL(", " AS DECIMAL(")
    for keys in (f"`a`, {shown})", f"OVER (PARTITION BY {shown})"):
        assert keys in body


def test_mysql_names_the_output_that_is_a_key_beside_the_last_of_the_rows_that_tie(
    tmp_path: Path,
) -> None:
    """The second SELECT has the key as a column of the first, by which MySQL takes `v` below both."""
    calls = "partition by v order by b)"
    sql = _read(
        tmp_path,
        "table g:\n    from rows\n    let v = a / b\n    where p\n    select id, v,"
        f" low = min(c) window({calls}, high = max(c) window({calls}\n" + READER,
    )
    inner, outer = re.findall(r"AS \(PARTITION BY (.*) ORDER BY", sql)
    assert inner == f"({re.findall('(CASE WHEN `p` .*) AS `v`', sql)[0]})"
    assert outer == "`v`, `__pietto_ties_0`"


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
        # MySQL stores the groups, so all their columns that the reader has tell the row together.
        (
            "table f:\n    from rows\n    where p\n    group by a, b\n"
            "    select a, b, m = max(b)\n"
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


# Relations `f` that a filter leaves rows out of, the table under its columns `a` and `b`, and the
# column by which a reader knows a row that its JOIN misses.
_REMOVED = {
    # The reader selects no `id`.
    "id": ("table f:\n    from rows\n    where b != 0\n    select id, a, b\n", "id"),
    "no id": ("table f:\n    from rows\n    where b != 0\n    select a, b\n", "row"),
    "values": (
        "table f:\n    from rows\n    where p\n    select a = b + 1, b = b * 2, c = coalesce(a, 1)\n",
        "row",
    ),
    "below": (
        "table e:\n    from rows\n    where b != 0\n    select a, b\ntable f:\n    from e\n"
        "    select a, b\n",
        "row",
    ),
    "above": (
        "table e:\n    from rows\n    select a, b\ntable f:\n    from e\n    where b != 0\n"
        "    select a, b\n",
        "row",
    ),
    # No row of `f` has None in them, but the rows that the ON removes do.
    "narrowed": (
        "table f:\n    from rows\n    let o = rows\n    inner join o on rows.a == o.id"
        " and rows.b is not None and rows.a != 0\n    select rows.a, rows.b\n",
        "row",
    ),
    "another table": (
        "table f:\n    from rows\n    let o = rows\n    inner join o on o.a == rows.id\n"
        "    where rows.b != 0\n    select rows.a, rows.b, i = o.id\n",
        "i",
    ),
    # `i` is None in a row of `f` without a partner.
    "missing itself": (
        "table f:\n    from rows\n    let o = rows\n    left join o on o.a == rows.id\n"
        "    where rows.b != 0\n    select rows.a, rows.b, i = o.id\n",
        "row",
    ),
    "over groups": (
        "table e:\n    from rows\n    group by a\n    select a, b = max(b)\ntable f:\n    from e\n"
        "    where b != 0\n    select a, b\n",
        "row",
    ),
    "over a DISTINCT": (
        "table e:\n    from bare\n    select distinct a, b\ntable f:\n    from e\n"
        "    where b != 0\n    select a, b\n",
        "row",
    ),
    "over a FULL JOIN": (
        "table e:\n    from rows\n    let o = rows\n    full join o on o.id == rows.a\n"
        "    select rows.a, o.b\ntable f:\n    from e\n    where b != 0\n    select a, b\n",
        "row",
    ),
    # Nothing reads `x`, which MySQL would compute for each row of a relation that it stores.
    "nothing": (
        "table f:\n    from bare\n    where b != 0\n    select a, b, x = 100 / a\n",
        "row",
    ),
}
# These have no column that is never None, and those that MySQL stores need none: a constant.
_CONSTANT = {"nothing", "over groups", "over a DISTINCT", "over a FULL JOIN"}
BARE = (
    "shape Bare:\n    a: Int | None\n    b: Int | None\n"
    'source bare: Bare = mysql.table("app.bare")\n'
)


@pytest.mark.parametrize("kind", ["left", "right"])
@pytest.mark.parametrize("shape", _REMOVED)
def test_mysql_takes_no_row_that_a_filter_removes_for_a_missing_one(
    tmp_path: Path, shape: str, kind: str
) -> None:
    """MySQL can test `7 % coalesce(r.b, 0)` on a row before the filter of `f` does, and the row
    may have None in each column that `g` reads."""
    relation, tells = _REMOVED[shape]
    first, second = ("rows", "f") if kind == "left" else ("f", "rows")
    r, o = ("r", "rows") if kind == "left" else ("f", "r")
    sql = _read(
        tmp_path,
        f"{BARE}{relation}table g:\n    from {first}\n    let r = {second}\n"
        f"    {kind} join r on {r}.a == {o}.a\n"
        f"    select {o}.id, v = 7 % coalesce({r}.b, 0), w = {r}.b\n{READER}",
    )
    # MySQL would store the relation, and compute each of its columns.
    assert "LIMIT" not in sql
    column = "__pietto_row" if tells == "row" else tells
    assert _guard(sql).startswith(
        f"(`{r}`.`{column}` IS NULL) OR `{r}`.`__pietto_kept`, IF("
    )
    assert (" AS `__pietto_row`" in sql) is (tells == "row")
    assert (" 1 AS `__pietto_row`" in sql) is (shape in _CONSTANT)


@pytest.mark.parametrize("kind", ["left", "inner"])
@pytest.mark.parametrize("compared", ["a", "b"])
def test_mysql_reads_a_relation_with_a_limit_before_a_value_of_its_columns(
    tmp_path: Path, kind: str, compared: str
) -> None:
    """MySQL computes `100 / rows.b` for `100 / r.b` where the JOIN compares the two, also for a row
    of `rows` whose `b` no row of `f` has."""
    sql = _read(
        tmp_path,
        "shape Keyed:\n    id: Int\n    a: Int | None\n    b: Int | None\n    by_id = unique(id)\n"
        'source keyed: Keyed = mysql.table("app.keyed")\n'
        "table f:\n    from keyed\n    where b != 0\n    select id, a, b\n    order by id\n"
        "    limit 9\n"
        "table g:\n    from rows\n    let r = f\n"
        f"    {kind} join r on r.{compared} == rows.{compared}\n"
        f"    select rows.id, v = 100 / r.b\n{READER}",
    )
    assert ("    1 AS `__pietto_kept`" in sql) is (compared == "b")
    if compared == "b":
        missing = "(`r`.`b` IS NULL) OR " if kind == "left" else ""
        assert _guard(sql).startswith(f"{missing}`r`.`__pietto_kept`")


@pytest.mark.parametrize(
    ("f", "keys"),
    [
        (
            "    group by b\n    select b, n = count()\n    order by b\n",
            "GROUP BY\n    `b`\n",
        ),
        (
            "    select b, n = rank() window(partition by a order by id)\n"
            "    order by b, n\n",
            "(PARTITION BY `a` ORDER BY ",
        ),
    ],
)
def test_mysql_takes_the_constant_of_a_relation_with_a_limit_for_no_key(
    tmp_path: Path, f: str, keys: str
) -> None:
    """The column `__pietto_kept` of a relation without a limit is a key of its groups and windows,
    since its rows differ by it."""
    sql = _read(
        tmp_path,
        f"table f:\n    from rows\n    where b != 0\n{f}    limit 3\n"
        "table g:\n    from rows\n    let r = f\n    left join r on r.b == rows.b\n"
        f"    select rows.id, v = 100 / r.b\n{READER}",
    )
    assert "    1 AS `__pietto_kept`" in sql
    assert "(`r`.`b` IS NULL) OR `r`.`__pietto_kept`" in _guard(sql)
    assert keys in sql, sql


@pytest.mark.parametrize("clause", ["where", "inner join extra on"])
@pytest.mark.parametrize(
    ("test", "apart"),
    [
        ("coalesce(m.v, 0) == coalesce(o.v, 0)", True),
        ("coalesce(m.v, 0) != coalesce(o.v, 0)", True),
        ("coalesce(m.v, rows.id) < coalesce(o.v, rows.id)", True),
        ("not (coalesce(m.v, 0) >= coalesce(o.v, 0))", True),
        ("(m.v is None) != (o.v is None)", True),
        ("same_value(m.v is None, o.v is None)", True),
        ("coalesce(m.v, 0) in (coalesce(o.v, 0),)", True),
        ("coalesce(m.v, 0) != coalesce(1, 0)", True),
        ("1 == m.v or m.v is None", False),
        ("m.v in (1,)", False),
        ("same_value(m.v, 1)", False),
        ("coalesce(m.v, 0) != coalesce(m.v, 0)", False),
        ("coalesce(m.v, 0) != coalesce(o.v, 1)", False),
    ],
)
def test_mysql_merged_constant_comparison(
    tmp_path: Path, clause: str, test: str, apart: bool
) -> None:
    """A missing row on just one side must still distinguish two copies of the same value."""
    sql = _read(
        tmp_path,
        "table marked:\n    from rows\n    select id, v = 1\n"
        "query q:\n    from rows\n    let m = marked\n    let o = marked\n    let extra = rows\n"
        "    left join m on m.id == rows.a\n    left join o on o.id == rows.b\n"
        f"    {clause} {test}\n    select id = rows.id\n",
    )
    assert ("LIMIT 18446744073709551615" in sql) is apart, sql


def test_mysql_merged_constant_comparison_through_another_table(tmp_path: Path) -> None:
    sql = _read(
        tmp_path,
        "table m:\n    from rows\n    select id, v = 1.5\n"
        "table o:\n    from rows\n    select id, v = 1.50\n"
        "table joined:\n    from rows\n    left join m on m.id == rows.a\n"
        "    left join o on o.id == rows.b\n    select id = rows.id, x = m.v, y = o.v\n"
        "query q:\n    from joined\n    where (x is None) == (y is None)\n    select id\n",
    )
    assert "LIMIT 18446744073709551615" in sql


@pytest.mark.parametrize(
    "keys",
    [
        "    group by m.v, o.v\n    select a = m.v, b = o.v, n = count()\n",
        "    select id = rows.id, a = m.v, b = o.v\n    order by m.v, o.v desc, rows.id\n",
    ],
    ids=["group by", "order by"],
)
@pytest.mark.parametrize(
    ("first", "second", "one"),
    [
        ("1.5", "1.5", True),
        ("1.5", "1.50", True),
        ("-1.5", "-(1.50)", True),
        ("0.0", "0.00", True),
        ("+1.5", "1.50", True),
        # The same expression with different scales on a summand.
        ('len("ab") + 0.5', 'len("ab") + 0.50', True),
        # Only the precision of the CAST differs.
        ("Decimal(1, 5, 0)", "Decimal(1, 6, 0)", True),
        ("1", "1.0", False),
        ("0.0", "-0.0", False),
        ("1.5", "1.05", False),
        ('"1.5"', '"1.50"', False),
    ],
)
def test_mysql_keeps_apart_two_spellings_of_a_constant_that_a_join_may_leave_out(
    tmp_path: Path, first: str, second: str, one: bool, keys: str
) -> None:
    """MySQL took the two keys for one: `(NULL, 1.50)` and `(NULL, NULL)` came as one group."""
    tables = (
        f"table m:\n    from rows\n    select id, v = {first}\n\n"
        f"table o:\n    from rows\n    select id, v = {second}\n\n"
    )
    joined = (
        "query q:\n    from rows\n    left join m on m.id == rows.id\n"
        "    left join o on o.id == rows.a\n"
    )
    sql = _read(tmp_path, tables + joined + keys)
    assert ("LIMIT 18446744073709551615" in sql) is one, sql


@pytest.mark.parametrize(
    ("first", "second", "stored"),
    [
        ("1", "2.5", 0),
        ('"a"', '"b"', 0),
        # CAST(1 AS DECIMAL(1, 0))
        ("Decimal(1, 5, 0)", "2.5", 1),
        # Each is a JSON_VALUE, as a collation can take the one for the other.
        ('"a"', '"A"', 2),
    ],
)
def test_mysql_stores_a_constant_whose_sql_is_a_call_for_a_row_that_a_join_may_leave_out(
    tmp_path: Path, first: str, second: str, stored: int
) -> None:
    """MySQL found such a value where the LEFT JOIN had found no row, so the query returned none."""
    sql = _read(
        tmp_path,
        f"table m:\n    from rows\n    select id, v = {first}\n\n"
        f"table o:\n    from rows\n    select id, v = {second}\n\n"
        "query q:\n    from rows\n    left join m on m.id == rows.id\n"
        "    left join o on o.id == rows.a\n    where m.v is None or o.v is None\n"
        "    select id = rows.id\n    order by o.v, m.v, rows.id\n",
    )
    assert sql.count("LIMIT 18446744073709551615") == stored, sql


def test_mysql_rechecks_stored_constants_when_a_filter_writes_texts_apart(
    tmp_path: Path,
) -> None:
    """Only the filter needs the two text literals written as calls."""
    joined = (
        "    from rows\n    left join m on m.id == rows.a\n"
        "    left join o on o.id == rows.b\n"
    )
    sql = _read(
        tmp_path,
        'table m:\n    from rows\n    select id, v = "a"\n'
        'table o:\n    from rows\n    select id, v = "A"\n'
        f"query grouped:\n{joined}"
        "    group by m.v, o.v\n    select a = m.v, b = o.v, n = count()\n"
        f"query q:\n{joined}"
        "    where m.v is None or o.v is None\n    select id = rows.id\n",
    )
    assert sql.count("JSON_VALUE(") == 2
    assert sql.count("LIMIT 18446744073709551615") == 2, sql


@pytest.mark.parametrize(
    ("second", "apart"), [("\u00e1", True), ("A", True), ("b", False)]
)
def test_mysql_sorts_by_two_texts_that_a_collation_takes_for_one(
    tmp_path: Path, second: str, apart: bool
) -> None:
    """`'a' IS NULL` and `'A' IS NULL` were one key of the ORDER BY, so a row without the second
    text came before one with it."""
    sql = _read(
        tmp_path,
        'table m:\n    from rows\n    select id, v = "a"\n\n'
        f'table o:\n    from rows\n    select id, v = "{second}"\n\n'
        "query q:\n    from rows\n    left join m on m.id == rows.id\n"
        "    left join o on o.id == rows.a\n    select id = rows.id\n"
        "    order by m.v, o.v, rows.id\n",
    )
    assert "`m`.`v` IS NULL," in sql and "`o`.`v` IS NULL," in sql
    assert ("JSON_VALUE(" in sql) is apart, sql


def test_mysql_tells_the_row_of_a_stored_relation_by_a_constant(tmp_path: Path) -> None:
    """A group can have None in each column. An output of the relation could fail."""
    sql = _read(
        tmp_path,
        "table f:\n    from rows\n    group by a\n    select a, b = max(b), n = Decimal(count(), 6, 2)\n"
        "table g:\n    from rows\n    let r = f\n"
        "    left join r on r.a == rows.a and r.b != 0\n"
        f"    select rows.id, v = 7 % coalesce(r.b, 0)\n{READER}",
    )
    assert "    1 AS `__pietto_row`" in sql
    assert _guard(sql).startswith("(`r`.`__pietto_row` IS NULL) OR (`r`.`b` <> 0), ")


@pytest.mark.parametrize("operands", ["e, k", "k, e, k"])
def test_mysql_tells_the_row_of_a_union_all_in_each_of_its_selects(
    tmp_path: Path, operands: str
) -> None:
    """The SELECTs of the operands are all its SQL."""
    sql = _read(
        tmp_path,
        "table e:\n    from rows\n    where b != 0\n    select a, b\n"
        "table k:\n    from rows\n    select a, b\n"
        f"table f:\n    union all {operands}\n"
        "table g:\n    from rows\n    let r = f\n"
        "    left join r on r.b is not None and r.a == rows.a\n"
        f"    select rows.id, v = 7 % coalesce(r.b, 0)\n{READER}",
    )
    selects = sql[sql.index("`f` AS (") : sql.index("`g` AS (")]
    count = len(operands.split(", "))
    assert selects.count("SELECT") == selects.count("    1 AS `__pietto_row`") == count
    assert "`r`.`__pietto_row` IS NULL" in _guard(sql)


# Relations `f` that MySQL stores, whose rows a filter kept, by their columns `a` and `b`.
_FILTERED = "table e:\n    from rows\n    where b != 0\n    select id, a, b\n"
_STORED = {
    "limit": f"{_FILTERED}table f:\n    from e\n    select id, a, b\n    order by id, a, b\n    limit 9\n",
    "groups": f"{_FILTERED}table f:\n    from e\n    group by b\n    select b, a = max(a)\n",
    "having": "table f:\n    from rows\n    group by a\n    select a, b = max(b)\n    having b != 0\n",
    "window": (
        f"{_FILTERED}table f:\n    from e\n"
        "    select a, b, n = count() window(partition by id)\n"
    ),
    "qualify": (
        "table f:\n    from rows\n    select a, b\n"
        "    qualify b != 0 and row_number() window(partition by a order by b) < 9\n"
    ),
    "union all": f"{_FILTERED}table f:\n    union all e, e\n",
    "union distinct": f"{_FILTERED}table f:\n    union distinct e, e\n",
    "except": (
        "table e:\n    from rows\n    where b == 0\n    select a, b\n"
        "table k:\n    from rows\n    select a, b\ntable f:\n    except distinct k, e\n"
    ),
    "full join": (
        f"{_FILTERED}table f:\n    from e\n    let o = rows\n"
        "    full join o on o.a == e.id\n    select o.a, e.b\n"
    ),
}
_UNFILTERED = {
    "limit": "table f:\n    from rows\n    select id, a, b\n    order by id, a, b\n    limit 100\n",
    "window": "table f:\n    from rows\n    select a, b = id, n = count() window(partition by a)\n",
    "union all": "table e:\n    from rows\n    select a, b = id\ntable f:\n    union all e, e\n",
    "one group": "table f:\n    from rows\n    select a = max(a), b = min(id)\n",
}
_COMPARED = (
    "table g:\n    from bare\n    let r = f\n    inner join r on r.b == bare.b\n"
)


@pytest.mark.parametrize("stored", _STORED)
def test_mysql_reads_the_row_of_a_stored_relation_before_a_value_of_a_compared_column(
    tmp_path: Path, stored: str
) -> None:
    """MySQL computes `bare.a / bare.b` for `bare.a / r.b`, also for a row of `bare` whose `b` no row
    of `f` has."""
    value = f"    select id = bare.a, v = bare.a / r.b\n{READER}"
    sql = _read(tmp_path, f"{BARE}{_STORED[stored]}{_COMPARED}{value}")
    kept = r"(`r`\.`__pietto_kept\d?`)"
    assert re.search(f"CASE WHEN {kept} THEN |IF\\({kept}, ", sql)
    # Nothing takes the place of a column that no JOIN compares. MySQL pushes a condition on it into a
    # FULL JOIN in any case.
    joined = _COMPARED.replace("r.b == bare.b", "r.a == bare.a")
    sql = _read(tmp_path, f"{BARE}{_STORED[stored]}{joined}{value}")
    assert bool(re.search(kept, sql)) is (stored == "full join")


@pytest.mark.parametrize("stored", ["limit", "window", "union all"])
@pytest.mark.parametrize("shape", ["groups", "window"])
def test_mysql_keeps_a_condition_on_a_key_behind_the_row_that_a_join_compares(
    tmp_path: Path, shape: str, stored: str
) -> None:
    """MySQL pushes the condition below the groups, and reads `bare.b` there for the key `r.b`."""
    outputs = {
        "groups": "    group by r.b\n    select r.b, n = count()\n",
        "window": "    select r.b, n = count() window(partition by r.b)\n",
    }[shape]
    reader = "table q:\n    from g\n    where 100 / b > 5\n    select b\n"
    sql = _read(tmp_path, f"{BARE}{_STORED[stored]}{_COMPARED}{outputs}{reader}")
    ((key, name),) = re.findall(r"    `r`\.`(\w+)` AS `(__pietto_kept\d?)`", sql)
    keys = {"groups": f"GROUP BY\n    `r`.`b`,\n    `r`.`{key}`"}
    assert keys.get(shape, f"(PARTITION BY `r`.`b`, `r`.`{key}`)") in sql
    assert f"WHERE (CASE WHEN `{name}` THEN (CASE WHEN `b` = 0 " in sql


@pytest.mark.parametrize("stored", _UNFILTERED)
def test_mysql_reads_an_unfiltered_row_before_using_its_join_key(
    tmp_path: Path, stored: str
) -> None:
    """A zero of bare.b need never occur in f. The division still needs a row of f."""
    reader = (
        "table q:\n    from bare\n    let r = f\n    left join r on r.b == bare.b\n"
        "    where 100 / r.b > 5\n    select i = bare.a, v = r.b\n"
    )
    sql = _read(tmp_path, BARE + _UNFILTERED[stored] + reader)
    assert sql.count("1 AS `__pietto_kept`") == (2 if stored == "union all" else 1)
    assert "`r`.`__pietto_kept`" in sql.partition("LEFT JOIN")[2]


@pytest.mark.parametrize("where", ["before", "beside", "on", "any"])
@pytest.mark.parametrize("shape", ["groups", "window", "having"])
def test_mysql_keeps_a_filter_that_can_move_to_an_equal_column(
    tmp_path: Path, where: str, shape: str
) -> None:
    """A test of the key alone can move to bare, ahead of a division pushed below the groups."""
    source = (
        _FILTERED + "table f:\n    from e\n    select id, a, b\n"
        if where == "before"
        else ""
    )
    join = _COMPARED if source else _COMPARED.replace(" = f", " = rows")
    if where == "any":
        join = "table g:\n    from rows\n    where b != 0 and any(t.b == rows.b for t in bare)\n"
    elif where == "beside":
        join += "    where r.b != 0\n"
    elif where == "on":
        join = join.rstrip() + " and r.b != 0\n"
    key = "rows.b" if where == "any" else "r.b"
    grouped = f"    group by {key}\n    select v = {key}, n = count()\n"
    reader = "table q:\n    from g\n    where 100 / v > 5\n    select v, n\n"
    if shape == "window":
        grouped = f"    select v = {key}, n = count() window(partition by {key})\n"
    elif shape == "having":
        join = join.replace("table g:", "table q:")
        reader = f"    having 100 / {key} > 5\n"
    sql = _read(tmp_path, BARE + source + join + grouped + reader)
    assert " AS `__pietto_kept`" in sql
    assert "CASE WHEN `__pietto_kept` THEN " in sql


@pytest.mark.parametrize(
    "keys",
    [
        "    group by r.v\n    select r.v, n = count()\n",
        "    select r.v, n = count() window(partition by r.v)\n",
    ],
)
def test_mysql_guards_the_computation_of_a_key_over_a_compared_column(
    tmp_path: Path, keys: str
) -> None:
    """Even a plain test of v can make MySQL compute it before it tests b."""
    value = "table f:\n    from rows\n    where b != 0\n    select a, b, v = 100 / b\n"
    reader = "table q:\n    from g\n    where v > 5\n    select v, n\n"
    sql = _read(tmp_path, BARE + value + _COMPARED + keys + reader)
    assert "CASE WHEN (`b` <> 0) THEN (CASE WHEN `b` = 0" in sql


def test_mysql_keeps_no_constant_for_a_key_without_a_comparison(tmp_path: Path) -> None:
    sql = _read(
        tmp_path,
        "table f:\n    from rows\n    where b != 0\n    group by a, b\n"
        "    select id = min(id), a, v = 100 / b\n"
        "table g:\n    from f\n    where v * 2 is None or v > 3\n    select id, a, v\n"
        "table q:\n    from g\n    where 60 / v > 3\n    select id, v\n",
    )
    assert "1 AS `__pietto_kept" not in sql
    assert "((`v` * 2) IS NULL) OR (`v` > 3) AS `__pietto_kept2`" in sql
    assert "WHERE (CASE WHEN `__pietto_kept2` THEN " in sql


_FULL = (
    "table f:\n    from rows\n    select id, v = 2 if a / b > 1 else id\n"
    "table g:\n    from bare\n    let r = f\n    full join r on r.id == bare.a\n"
)


@pytest.mark.parametrize(
    ("relations", "count"),
    [
        (
            f"{_FULL}    select bare.b, r.v\ntable q:\n    from g\n    where v is None\n    select b\n",
            1,
        ),
        (
            f"{_FULL}    select bare.b, w = r.v * 2\n"
            "table q:\n    from g\n    where w is None or not (w is not None)\n    select b\n",
            2,
        ),
        (
            f"{_FULL}    where r.v is None\n    select bare.b\ntable q:\n    from g\n    select b\n",
            1,
        ),
        (
            f"{_FULL}    let s = bare\n    left join s on s.b == bare.b and r.v is None\n"
            "    select bare.b, c = s.a\ntable q:\n    from g\n    select b, c\n",
            1,
        ),
        # MySQL pushes a condition on an output of groups that is no key into their HAVING.
        (
            "table f:\n    from rows\n    group by a, b\n"
            "    select a, b, i = min(id), v = coalesce(a / b, 2)\n"
            "table q:\n    from bare\n    let r = f\n    left join r on r.i == bare.a\n"
            "    where r.v is None or r.v > 2\n    select bare.b\n",
            1,
        ),
        # Neither can MySQL fail to compute a column, nor does it push a test into a window.
        (
            f"{_FULL.replace('2 if a / b > 1 else id', 'b')}    where r.v is None\n"
            "    select bare.b\ntable q:\n    from g\n    select b\n",
            0,
        ),
        (
            "table f:\n    from rows\n"
            "    select a, i = id, v = coalesce(a / b, 2), n = count() window(partition by a)\n"
            "table q:\n    from bare\n    let r = f\n    left join r on r.i == bare.a\n"
            "    where r.v is None or r.v > 2\n    select bare.b\n",
            0,
        ),
    ],
)
def test_mysql_tests_a_value_of_a_full_join_for_none_in_each_row(
    tmp_path: Path, relations: str, count: int
) -> None:
    """MySQL takes an `IS NULL` that it pushes into the SELECT where the value is never NULL for a
    constant, and computes the value while it plans, over a row that a filter removes."""
    sql = _read(tmp_path, BARE + relations)
    assert sql.count(" <=> NULL)") == count


@pytest.mark.parametrize("join", ["full", "left"])
@pytest.mark.parametrize("value", ["100 / b", "2.5 / x", "10.5 / c"])
@pytest.mark.parametrize("named", [False, True])
def test_mysql_repeats_the_group_key_in_the_window_after_a_null_test(
    tmp_path: Path, join: str, value: str, named: bool
) -> None:
    """ONLY_FULL_GROUP_BY requires the same test in the output, group and partition."""
    divisor = value[-1]
    groups = "table grouped:\n    from f\n    group by v\n    select v, id = min(id)\n"
    spec = "window(partition by v order by a)"
    window = f"    let w = {spec}\n" if named else ""
    call = "rank() window w" if named else f"count() {spec}"
    sql = _read(
        tmp_path,
        f"table f:\n    from rows\n    where {divisor} != 0\n    select id, v = {value}\n"
        f"{groups if join == 'left' else ''}"
        f"table j:\n    from rows\n    let r = {'grouped' if join == 'left' else 'f'}\n"
        f"    {join} join r on r.id == rows.id\n    select rows.a, r.v\n"
        f"table g:\n    from j\n{window}    where v is None or v < 60\n"
        f"    group by a, v\n    select a, v, n = count(), pos = {call}\n"
        "table q:\n    from g\n    where 60 / v > 3\n    select a, v, n, pos\n",
    )
    partition = sql.partition("PARTITION BY ")[2].partition("ORDER BY ")[0]
    assert "`v` <=> NULL" in partition
    assert "`v` IS NULL" not in partition


def test_mysql_asks_a_full_join_only_for_what_it_reads(tmp_path: Path) -> None:
    """MySQL makes no inner JOIN of it, and tests a condition of the reader after the filter."""
    relation, _ = _REMOVED["no id"]
    sql = _read(
        tmp_path,
        f"{relation}table g:\n    from rows\n    let r = f\n    full join r on r.a == rows.a\n"
        f"    select rows.id, v = 7 % coalesce(r.b, 0)\n{READER}",
    )
    assert "__pietto_row" not in sql
    assert "LIMIT" not in sql
    assert " IS NULL)) OR `__pietto_full`.`" in sql


def test_mysql_tells_the_row_of_a_full_join_that_reads_a_value_alone(
    tmp_path: Path,
) -> None:
    """To ask a value that can fail is to compute it."""
    sql = _read(
        tmp_path,
        "table f:\n    from rows\n    where b != 0\n    select w = 100 / b\n"
        "table g:\n    from rows\n    let r = f\n    full join r on r.w == rows.id\n"
        f"    select rows.id, v = 60 / coalesce(r.w, 1)\n{READER}",
    )
    assert sql.count("    `r`.`__pietto_row` AS `__pietto_full_") == 2
    assert re.match(r"\(`__pietto_full`\.`__pietto_full_\d` IS NULL\) OR ", _guard(sql))


@pytest.mark.parametrize("tested", ["p", "id"])
def test_mysql_tells_the_row_of_a_table_by_a_field_that_is_never_none(
    tmp_path: Path, tested: str
) -> None:
    """The ON tests a table, which has its `id` whether or not the relation reads it."""
    sql = _read(
        tmp_path,
        "shape Loose:\n    id: Int\n    a: Int | None\n    p: Bool | None\n"
        'source loose: Loose = mysql.table("app.loose")\n'
        "table g:\n    from rows\n    let r = loose\n"
        f"    left join r on r.a == rows.a and r.{tested} == {'True' if tested == 'p' else 5}\n"
        f"    select rows.id, v = 7 % coalesce(r.a, 0)\n{READER}",
    )
    assert _guard(sql).startswith("(`r`.`id` IS NULL) OR (")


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
        (
            'date_trunc("week", add_months(d, b))',
            "> r.d",
            "DATE_ADD(DATE '0001-01-01', INTERVAL TIMESTAMPDIFF(WEEK, DATE '0001-01-01',"
            " DATE_ADD(`d`, INTERVAL `b` * 0 MONTH)) WEEK)",
        ),
        (
            "months_between(d, add_months(d, b))",
            "> 5",
            "CAST(TIMESTAMPDIFF(MONTH, DATE '0001-01-01', {0}) - {1}"
            " - (DATE_ADD(`d`, INTERVAL TIMESTAMPDIFF(MONTH, DATE '0001-01-01', {0}) - {1}"
            " MONTH) > {0}) AS SIGNED)".format(
                "DATE_ADD(`d`, INTERVAL `b` * 0 MONTH)",
                "TIMESTAMPDIFF(MONTH, DATE '0001-01-01', `d`)",
            ),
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
    # Around a computed Date stands the CASE that keeps it None in a missing row.
    after = r"\)( AS DECIMAL\(38, 8\)\)| ELSE NULL END)? AS `v`"
    assert re.search(f", {re.escape(other)}{after}", sql)


@pytest.mark.parametrize(
    ("value", "nullable"),
    [
        ("add_months(d, b)", False),
        ("coalesce(add_months(d, b), d)", True),
        ("(add_months(d, b) if a > 1 else d)", True),
    ],
)
def test_mysql_joins_by_a_test_of_a_guarded_date(
    tmp_path: Path, value: str, nullable: bool
) -> None:
    """MySQL knows that DATE_ADD is NULL without its row, so the test makes an inner JOIN of the
    outer one. A CASE around the guard hid that, and a statement took four times as long."""
    sql = _read(tmp_path, BEHIND_A_LEFT_JOIN.format(f"{value}, d", "r.v > r.d"))
    assert "IF(`p`, " in sql
    assert ("CASE WHEN TRUE THEN IF(`p`, " in sql) is nullable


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


TESTS_FIRST = (
    "table g:\n    from rows\n    where id < 50 and a / b > 1\n    select id, d\n"
)
KEYED = (
    "table g:\n    from rows\n    where id < 50\n    select id, v = a / b\n"
    "table h:\n    from g\n    select id, {0}\n"
    "table w:\n    from h\n    select:\n        id\n        {1}\n"
    "        n = {2} window(partition by {3})\n"
    "table q:\n    from w\n    where {1:.1} > 1\n    select id, n\n"
)
JOIN_ROWS = "table q:\n    from rows\n    let o = rows\n    inner join o on "
OF_OTHER = "o.id < 50 and o.a / o.b > 1"


@pytest.mark.parametrize(
    ("relations", "guards"),
    [
        # The relation compares the column of the first test with one of another table.
        (f"{JOIN_ROWS}o.id == rows.id\n    where {OF_OTHER}\n    select o.id\n", 1),
        (f"{JOIN_ROWS}o.id == rows.id and {OF_OTHER}\n    select o.id\n", 1),
        (
            "table q:\n    from rows\n    let o = rows\n    cross join o\n"
            f"    where o.id == rows.id and {OF_OTHER}\n    select o.id\n",
            1,
        ),
        (
            f"table q:\n    from rows\n    where any(o.id == rows.id and {OF_OTHER} "
            "for o in rows)\n    select id\n",
            1,
        ),
        # MySQL finds an equality here too, but not where no `not` makes one.
        *(
            (
                "table q:\n    from rows\n    let o = rows\n    cross join o\n"
                f"    where {test} and {OF_OTHER}\n    select o.id\n",
                guards,
            )
            for test, guards in (
                ("not (o.id != rows.id)", 1),
                ("not (o.id != rows.id or rows.p)", 1),
                ("o.id in (rows.id)", 1),
                ("not (o.id not in (rows.id))", 1),
                ("not not (o.id != rows.id)", 0),
                ("o.id not in (rows.id)", 0),
                ("o.id in (rows.id, 7)", 0),
                # Its parser drops a unary plus, but no other operator.
                ("+o.id == rows.id", 1),
                ("not (rows.id != ++o.id)", 1),
                ("o.id in (+rows.id)", 1),
                ("-o.id == rows.id", 0),
            )
        ),
        (
            "table g:\n    from rows\n    where id < 50 and a / b > 1\n    select n = +id\n"
            "table q:\n    from rows\n    inner join g on g.n == rows.c\n    select rows.id\n",
            1,
        ),
        # MySQL tests the parts of a `not (... or ...)` one after the other too.
        *(
            (
                f"{JOIN_ROWS}o.id == rows.id\n    where not ({parts})\n    select o.id\n",
                guards,
            )
            for parts, guards in (
                ("o.id >= 50 or o.a / o.b <= 1", 1),
                ("o.x == 1.0 or not (o.id < 50 and o.a / o.b > 1)", 1),
                ("o.a / o.b <= 1 or o.id >= 50", 0),
                ("o.id >= 50 and o.a / o.b <= 1", 0),
            )
        ),
        # A reader does, also under another name, and after a statement that does not.
        *(
            (
                f"{TESTS_FIRST}table q:\n    from rows\n    {join} join g on g.id == rows.id\n"
                "    select rows.id\n",
                1,
            )
            for join in ("inner", "left", "right")
        ),
        (
            f"{TESTS_FIRST}table q0:\n    from g\n    select id\n"
            "table h:\n    from g\n    select n = id\n"
            "table q:\n    from rows\n    inner join h on h.n == rows.id\n    select rows.id\n",
            1,
        ),
        # The test reads an output that is computed with such a column.
        (
            "table h:\n    from rows\n    select id, a, b, n = id * 2\n"
            "table g:\n    from h\n    where n < 50 and a / b > 1\n    select id\n"
            "table q:\n    from rows\n    inner join g on g.id == rows.id\n    select rows.id\n",
            1,
        ),
        # The value reads such a column: MySQL can compute it before a test of another.
        (f"{JOIN_ROWS}o.b == rows.b\n    where {OF_OTHER}\n    select o.id\n", 1),
        # MySQL pushes the test of a reader to a key of each window. It merges the relations below
        # first, and compares two values without a unary plus.
        *(
            (KEYED.format(*form), guards)
            for form, guards in (
                (("v", "v", "count()", "v"), 1),
                (("v", "v", "count()", "+v"), 1),
                (("v", "w = +v", "count()", "v"), 1),
                (("v", "w = +v", "count()", "+v"), 1),
                # The window reads another relation, with a column for each value.
                (("v", "v", "sum(v * 2)", "+v"), 1),
                (("v", "v", "count()", "-v"), 0),
                (("v", "v", "count()", "id"), 0),
                # The relation between them gives the column a second name.
                (("v, w = v", "v", "count()", "w"), 1),
                (("v, w = +v", "w", "count()", "v"), 1),
                (("v, w = v + 0", "v", "count()", "w"), 0),
            )
        ),
        # MySQL has no other table for the test, or it stands behind the value.
        (f"{TESTS_FIRST}table q:\n    from g\n    select id\n", 0),
        (
            f"{TESTS_FIRST}table q:\n    from rows\n    inner join g on g.d == rows.d\n"
            "    select rows.id\n",
            0,
        ),
        (
            f"{JOIN_ROWS}o.id == rows.id\n    where o.a / o.b > 1 and o.id < 50\n"
            "    select o.id\n",
            0,
        ),
    ],
)
def test_mysql_guards_a_value_behind_a_test_that_can_move(
    tmp_path: Path, relations: str, guards: int
) -> None:
    """MySQL can test `id < 50` on the other column of `g.id == rows.id`, and then reads `rows`
    by the quotient alone (b-oldrows/d/eq.py, 8.4.13.1: error 1690 for a row that `id` removes)."""
    sql = _read(tmp_path, relations)
    test = r"(?:`\w+`\.)?`(?:id|n)` < 50|NOT \(`o`\.`id` >= 50\)"
    found = re.findall(rf"(?:CASE WHEN \(|IF\()\(?(?:{test})", sql)
    assert len(found) == guards, sql


STORED = (
    "table g:\n    from rows\n    select id, a, c, v = {0},"
    " n = count() window(partition by {0})\n"
)
GROUPED = "table g:\n    from rows\n    let v = a / b\n    group by v\n    select v, a = max(a), id = min(id)\n"
MERGED = "table g:\n    from rows\n    select id, a, v = a / b, w = 100 / (a / b)\n"
OTHER, EQUAL = "a > 3 and 100 / v > 3", "v != 0 and 100 / v > 3 and v == 1"


@pytest.mark.parametrize(
    ("relations", "guard"),
    [
        # MySQL pushes the second test into the relation, on whose key it is, and not the first.
        (
            f"{STORED.format('a / b')}table q:\n    from g\n    where {OTHER}\n",
            "`a` > 3",
        ),
        (f"{STORED.format('b')}table q:\n    from g\n    where {OTHER}\n", "`a` > 3"),
        (
            f"{STORED.format('c / b')}table q:\n    from g\n    where {OTHER}\n",
            "`a` > 3",
        ),
        (f"{GROUPED}table q:\n    from g\n    where {OTHER}\n", "`a` > 3"),
        (
            f"{STORED.format('b')}table q:\n    from g\n    where not (a <= 3 or 100 / v <= 3)\n",
            "NOT (`a` <= 3)",
        ),
        (
            f"{STORED.format('b')}table h:\n    from g\n    select id, a, w = 100 / (v + 1)\n"
            "table q:\n    from h\n    where a > 3 and w > 3\n",
            "`a` > 3",
        ),
        (
            f"{STORED.format('b')}table q:\n    from rows\n    inner join g on g.id == rows.a\n"
            f"    where g.a > 3 and 100 / g.v > 3\n",
            "`g`.`a` > 3",
        ),
        (
            f"{STORED.format('b')}table q:\n    from rows\n"
            "    where any(o.id == rows.a and o.a > 3 and 100 / o.v > 3 for o in g)\n",
            "`_pietto_value_1`.`a` > 3",
        ),
        # It puts the 1 in place of `v` in the first test, and drops that.
        (
            f"{STORED.format('a / b')}table q:\n    from g\n    where {EQUAL}\n",
            "`v` <> 0",
        ),
        (f"{MERGED}table q:\n    from g\n    where {EQUAL}\n", "`v` <> 0"),
        (
            f"{MERGED}table q:\n    from g\n    where v != 0 and w > 3 and v in (1)\n",
            "`v` <> 0",
        ),
        (
            "table q:\n    from rows\n    where a + b != 0 and 100 / (a + b) > 3 and a + b == 1\n",
            "(`a` + `b`) <> 0",
        ),
        *(
            (
                f"{MERGED}table q:\n    from g\n    where v != 0 and w > 3 and {test}\n",
                "`v` <> 0",
            )
            for test in (
                "v == a and a == 1",
                "same_value(v, 1)",
                "1 <= v <= 1",
                "any(o.a == g.a and g.v == 1 for o in rows)",
            )
        ),
        (
            f"{MERGED}table q:\n    from g\n    where a != 0 and 100 / a > 3 and a == v\n",
            "`a` <> 0",
        ),
        # The rows of a QUALIFY stand in a relation of their own.
        (
            "table q:\n    from rows\n    select id = 1\n    qualify a > 3 and 100 / b > 3"
            " and count() window(partition by b) > 0\n",
            "`__pietto_qualify_1` > 3",
        ),
        # Here MySQL makes the tests in their order.
        (f"{MERGED}table q:\n    from g\n    where v != 0 and 100 / v > 3\n", None),
        (
            f"{MERGED}table q:\n    from g\n    where v != 0 and w > 3 and 1 <= v <= 5\n",
            None,
        ),
        (
            f"{STORED.format('b')}table q:\n    from g\n    where v != 0 and 100 / v > 3\n",
            None,
        ),
        (
            f"{STORED.format('a / b')}table q:\n    from g\n    where v == 1 and 100 / v > 3\n",
            None,
        ),
        (
            f"{STORED.format('b')}table q:\n    from g\n    where v != 0 and 100 / a > 3\n",
            None,
        ),
        (
            "table q:\n    from rows\n    where b != 0 and 100 / b > 3 and b == 1\n",
            None,
        ),
        (
            "table g:\n    from rows\n    select id, a, v = b\n    order by id, a, v\n    limit 5\n"
            f"table q:\n    from g\n    where {OTHER}\n",
            None,
        ),
    ],
)
def test_mysql_guards_a_value_whose_test_it_makes_without_an_earlier_one(
    tmp_path: Path, relations: str, guard: str | None
) -> None:
    """Error 1690 for a row that the earlier test removes (sweepq3-check2/min4.py, r3k/forms3.py)."""
    has_select = "qualify" in relations
    sql = _read(tmp_path, relations + ("" if has_select else "    select id = 1\n"))
    reader = sql.rsplit("\nWHERE", 1)[-1]
    if guard is None:
        assert "CASE WHEN (" not in reader
    else:
        assert f"CASE WHEN ({guard}) THEN" in reader


@pytest.mark.parametrize("first", ("", "    where a > 3\n"))
def test_mysql_copies_no_test_whose_guard_stays_with_the_reader(
    tmp_path: Path, first: str
) -> None:
    """A relation with two failing keys has the tests of its reader; 100 / v needs the `a > 3`."""
    relation = STORED.format("a / b").replace("id, a, c", "id, a, c, u = c / b")
    between = f"table h:\n    from g\n{first}    select id, a, v, u\n"
    second = "100 / v > 3" if first else OTHER
    sql = _read(
        tmp_path,
        relation.replace("partition by a / b", "partition by a / b, c / b")
        + f"{between}table q:\n    from h\n    where u > 0 and {second}\n    select id\n",
    )
    assert "100" not in _clause(sql, "g", "WHERE")


def test_mysql_converts_what_a_def_computes_under_a_test(tmp_path: Path) -> None:
    """Each part of a def has the place of its call, as the value and the NULL of a guard had."""
    for more, test, given in (("", "m != 0", ""), (", p: Bool", "p", ", p")):
        sql = _read(
            tmp_path,
            f"def f(v: Decimal, m: Int | None{more}) -> Decimal | None:"
            f" return v / m if {test} else None\n"
            f"table q:\n    from rows\n    select id, r = f(c, b{given})\n",
        )
        converted = r"^    CAST\(CASE WHEN .* AS DECIMAL\(.* AS `r`$"
        assert re.search(converted, sql, re.MULTILINE), sql


@pytest.mark.parametrize(
    ("where", "let", "reader"),
    [
        ("    where id < 50\n", "r = a / b", "v > 1"),
        # What the relation keeps for its reader is a key already.
        ("", "r = id < 50", "w and 100 / (v + 1) > 2"),
    ],
)
def test_mysql_groups_by_a_value_once(
    tmp_path: Path, where: str, let: str, reader: str
) -> None:
    """0.2.8 emitted both, and GROUP BY refuses a key that stands there twice."""
    sql = _read(
        tmp_path,
        f"table f:\n    from rows\n{where}    select id, a, b\n"
        f"table g:\n    from f\n    let o = a / b\n    let {let}\n"
        "    group by o, r\n    select v = o, w = r, n = count()\n"
        f"table q:\n    from g\n    where {reader}\n    select w, n\n",
    )
    (keys,) = re.findall(r"\nGROUP BY\n(.*?)\n\)", sql, re.DOTALL)
    keys = keys.split(",\n")
    assert len(keys) == len(set(keys)), sql


@pytest.mark.parametrize(
    ("value", "key", "guards"),
    [
        ("a / b", "a / b", 1),
        ("a / b", "+(a / b)", 1),
        ("a / b", "b / a", 0),
        ("a / b if a > 1 else 0", "a / b if a > 1 else 0", 1),
        ("a / b if a > 1 else 0", "a / b if a > 2 else 0", 0),
        # MySQL's parser moves a `not` into the test, and reads one option as an equality.
        ("a / b if a > 1 else 0", "a / b if not (a <= 1) else 0", 1),
        ("a / b if a > 1 else 0", "a / b if not (a < 1) else 0", 0),
        ("a / b if a not in (1) else 0", "a / b if not not (a != 1) else 0", 1),
        ("a / b if a in (1, 2) else 0", "a / b if not (a not in (1, 2)) else 0", 1),
        ("a / b if a is None else 0", "a / b if not (a is not None) else 0", 1),
        ('a / b if k like "x%" else 0', 'a / b if not (k not like "x%") else 0', 1),
        ("a / b if p else 0", "a / b if not p else 0", 0),
        # So it does into an AND or an OR, and has one with those inside it.
        (
            "a / b if a > 1 and (p or b > 2) else 0",
            "a / b if not (a <= 1 or not p and b <= 2) else 0",
            1,
        ),
        (
            "a / b if a > 1 or (p or b > 2) else 0",
            "a / b if a > 1 or p or b > 2 else 0",
            1,
        ),
        ("a / b if a > 1 or p else 0", "a / b if not (a <= 1 or not p) else 0", 0),
        # A window's key holds a Decimal quotient as the `round` that gives its own places.
        ("c / b", "c / b", 1),
        ("c / c + c", "c / c + c", 1),
        ("c / c", "round(c / c, 2)", 0),
    ],
)
def test_mysql_guards_a_value_that_a_key_writes_again(
    tmp_path: Path, value: str, key: str, guards: int
) -> None:
    """MySQL pushes the test of `v` to the rows where the key of the window is the same value
    (sweepo1/d/sib.py, 8.4.13.1: error 1690 for a row that `id` removes)."""
    relations = (
        "table g:\n    from rows\n    where id < 50\n    select id, a, b, c, k, p\n"
        f"table w:\n    from g\n    select:\n        id\n        v = {value}\n"
        f"        n = count() window(partition by {key})\n"
        "table q:\n    from w\n    where v > 1\n    select id, n\n"
    )
    sql = _read(tmp_path, relations)
    # In the output and in the key.
    assert sql.count("CASE WHEN `__pietto_kept` THEN") == 2 * guards, sql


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


@pytest.mark.parametrize("key", ["g.a", "+g.a"])
@pytest.mark.parametrize("side", ["o.a", "+o.a"])
def test_mysql_groups_a_relation_joined_to_itself_by_no_hash_key(
    tmp_path: Path, key: str, side: str
) -> None:
    """MySQL hashes `g` by the column that the JOIN compares, also behind a unary plus, and can
    then take the hash key for a sorted one."""
    relations = (
        "table g:\n    from rows\n    group by a\n    select a, n = count()\n"
        f"table q:\n    from g\n    let o = g\n    inner join o on {side} == g.a\n"
        f"    let k = {key}\n    group by k\n    select k, m = max(o.n)\n"
        "    order by k\n    limit 2\n"
    )
    written = key.replace("g.a", "`g`.`a`")
    groups = f"GROUP BY\n    {written},\n    COALESCE(`g`.`a`, `g`.`a`)\nORDER BY"
    assert groups in _read(tmp_path, relations)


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
    assert sql.count(computed) == 3, "in the select list and twice in ORDER BY"
    assert ("MIN(`b`)" in sql) is ("MIN(`b`)" in computed)
    assert "\nHAVING\n    `b` <> 0\n" in sql
    assert "MIN(`b`)" not in _read(tmp_path, groups)


def _clause(sql: str, relation: str, clause: str) -> str:
    """The test of a `clause` of the CTE of `relation`, "" where it has none."""
    (body,) = re.findall(rf"`{re.escape(relation)}` AS \(\n(.*?)\n\)", sql, re.DOTALL)
    found = re.search(rf"\n{clause}\s+(.*?)(?:\n[A-Z]|\Z)", body, re.DOTALL)
    return found[1] if found else ""


@pytest.mark.parametrize(
    ("value", "test", "having"),
    [
        ("a / b", "max(b) != 0", "MAX(`b`) <> 0"),
        ("a % b", "sum(b) != 0", "COALESCE(SUM(`b`), 0) <> 0"),
        ("100 / sum(b)", "sum(b) != 0", "COALESCE(SUM(`b`), 0) <> 0"),
        ("min(id) + a / b", "not (max(b) == 0)", "NOT (MAX(`b`) = 0)"),
        ("a / b", "max(b) + 1 > 1 and n > 1", "(MAX(`b`) + 1) > 1"),
        ("a / b", "max(b) in (1, 2)", "MAX(`b`) IN (1, 2)"),
    ],
)
def test_mysql_computes_an_output_of_groups_only_where_a_split_having_keeps_them(
    tmp_path: Path, value: str, test: str, having: str
) -> None:
    """Such a test stands in a query over the groups, which MySQL computes whole."""
    sql = _read(
        tmp_path,
        "table q:\n    from rows\n    group by a, b\n"
        f"    select a, b, n = count(), v = {value}\n    having {test}\n",
    )
    assert having in _clause(sql, "$groups$q", "HAVING")
    # A part without an aggregate is computed before the HAVING.
    assert re.search(r"(DIV CAST\(|% )`[ab]`", sql) is None


GROUPS = (
    "table g:\n    from rows\n    group by a, b\n"
    "    select id = min(id), d = max(d), a, b, m = max(b), n = count(), v = a / b\n"
)


@pytest.mark.parametrize(
    ("reader", "where", "having"),
    [
        ("    from g\n    where m != 0\n", "", "MAX(`b`) <> 0"),
        # A test of the keys alone needs no groups.
        ("    from g\n    where b != 0\n", "`b` <> 0", ""),
        ("    from g\n    where b != 0 and m > 0\n", "`b` <> 0", "MAX(`b`) > 0"),
        (
            "    from g\n    where m != 0 or n > 1\n",
            "",
            "(MAX(`b`) <> 0) OR (COUNT(*) > 1)",
        ),
        (
            "    from g\n    inner join t on t.id == g.id and g.m != 0\n",
            "",
            "MAX(`b`) <> 0",
        ),
        (
            "    from g\n    inner join t on t.id == g.id\n    where g.m != 0\n",
            "",
            "MAX(`b`) <> 0",
        ),
        # The row of a group that fails the ON is not in the result, whatever the JOIN keeps.
        (
            "    from t\n    left join g on t.id == g.id and g.m != 0\n",
            "",
            "MAX(`b`) <> 0",
        ),
        (
            "    from g\n    right join t on t.id == g.id and g.m != 0\n",
            "",
            "MAX(`b`) <> 0",
        ),
        # The later JOIN has only the groups that pass.
        (
            "    from t\n    let h = t\n    inner join g on t.id == g.id and (g.m is None or g.m != 0)\n"
            "    right join h on h.id == t.id\n",
            "",
            "(MAX(`b`) IS NULL) OR (MAX(`b`) <> 0)",
        ),
        # A row without a match fails this test as well.
        (
            "    from t\n    left join g on t.id == g.id\n    where g.m != 0\n",
            "",
            "MAX(`b`) <> 0",
        ),
        (
            "    from t\n    where any(g.id == t.id and g.m != 0 for g in g)\n",
            "",
            "MAX(`b`) <> 0",
        ),
        # Another test leaves out a row without a match.
        (
            "    from g\n    full join t on t.id == g.id\n"
            "    where (g.m is None or g.m != 0) and not (g.n is None)\n",
            "",
            "((MAX(`b`) IS NULL) OR (MAX(`b`) <> 0)) AND (NOT (COUNT(*) IS NULL))",
        ),
        # The `where` would show a row without a match, which the test of the group would make.
        (
            "    from t\n    left join g on t.id == g.id\n    where g.m is None\n",
            "",
            "",
        ),
        ("    from g\n    left join t on t.id == g.id and g.m != 0\n", "", ""),
        # This one shows no group without a match, and so none that fails the ON.
        (
            "    from g\n    left join t on t.id == g.id and g.m != 0\n    where t.b > 0\n",
            "",
            "MAX(`b`) <> 0",
        ),
        (
            # So does the condition of a later JOIN, whose rows have the one of this.
            "    from g\n    let h = t\n    left join t on t.id == g.id and g.m != 0\n"
            "    inner join h on h.id == t.id\n",
            "",
            "MAX(`b`) <> 0",
        ),
        (
            "    from t\n    let h = t\n    left join g on t.id == g.id\n"
            "    inner join h on h.id == g.id\n    where g.m is None or g.m != 0\n",
            "",
            "(MAX(`b`) IS NULL) OR (MAX(`b`) <> 0)",
        ),
        # A row of the second JOIN stays, with none of the first.
        (
            "    from t\n    let h = t\n    left join g on t.id == g.id\n"
            "    right join h on h.id == g.id\n    where g.m is None or g.m != 0\n",
            "",
            "",
        ),
        # An `any` before a JOIN is one of its own.
        (
            "    from t\n    let h = t\n    where any(g.id == t.id and g.m != 0 for g in g)\n"
            "    inner join h on h.id == t.id\n",
            "",
            "MAX(`b`) <> 0",
        ),
        (
            "    from g\n    inner join t on t.id == g.m\n    where t.b != 0 or g.m != 0\n",
            "",
            "",
        ),
        # Without the group, the second JOIN would find a row where it has none.
        (
            "    from t\n    let h = t\n    left join g on t.id == g.id\n"
            "    right join h on h.id == t.id and (g.m is None or g.m != 0)\n",
            "",
            "",
        ),
        # The value itself is no test of another.
        ("    from g\n    where v > 5\n", "", ""),
        # Each of two reads shows other groups.
        (
            "    from g\n    let h = g\n    inner join h on h.id == g.id and h.m != 0\n",
            "",
            "",
        ),
    ],
)
def test_mysql_computes_an_output_of_groups_only_where_the_reader_keeps_them(
    tmp_path: Path, reader: str, where: str, having: str
) -> None:
    """MySQL computes a relation of groups whole before its reader tests a row."""
    relation = "table t:\n    from rows\n    select id, b, d\n"
    of = "t" if "    from t\n" in reader else "g"
    sql = _read(
        tmp_path, f"{relation}{GROUPS}table q:\n{reader}    select id = {of}.id\n"
    )
    assert _clause(sql, "g", "WHERE") == where
    assert _clause(sql, "g", "HAVING") == having
    assert ("MIN(`b`)" in sql) is (having != "")


@pytest.mark.parametrize(
    ("between", "test"),
    [
        ("    from g\n    select id, b, m, v\n", "m != 0"),
        # The rows of a partition, of a group and of a `distinct` pass the test together.
        (
            "    from g\n    select id, b, m, v, r = rank() window(partition by m order by id)\n",
            "m != 0",
        ),
        (
            "    from g\n    group by m\n    select m, id = min(id), v = max(v)\n",
            "m != 0",
        ),
        (
            "    from g\n    group by m\n    select m, id = min(id), v = max(v)\n    having m != 0\n",
            "id > 0",
        ),
    ],
)
def test_mysql_moves_the_test_of_a_later_reader_into_the_groups(
    tmp_path: Path, between: str, test: str
) -> None:
    sql = _read(
        tmp_path,
        f"{GROUPS}table h:\n{between}table q:\n    from h\n    where {test}\n    select id, v\n",
    )
    assert _clause(sql, "g", "HAVING") == "MAX(`b`) <> 0"


@pytest.mark.parametrize(
    ("relation", "test"),
    [
        # A window of other rows reads each row, and a `limit` counts it.
        ("    from g\n    select id, m, v, r = rank() window(order by id)\n", "m != 0"),
        (
            "    from g\n    select id, m, v, r = rank() window(partition by v order by id)\n",
            "m != 0",
        ),
        (
            "    from g\n    group by m\n    select m, id = min(id), v = max(v)\n",
            "id != 0",
        ),
        (
            "    from g\n    select id, m, v, a, b\n    order by a, b\n    limit 3\n",
            "m != 0",
        ),
    ],
)
def test_mysql_moves_no_test_past_what_reads_the_rows_that_it_drops(
    tmp_path: Path, relation: str, test: str
) -> None:
    sql = _read(
        tmp_path,
        f"{GROUPS}table h:\n{relation}table q:\n    from h\n    where {test}\n    select id, v\n",
    )
    assert _clause(sql, "g", "HAVING") == ""


@pytest.mark.parametrize(
    ("reader", "clause", "test"),
    [
        (
            "where b != 0 and m > 0 and 100 / b > 5",
            "HAVING",
            "IF((MAX(`b`) > 0) AND ((CASE WHEN MIN(`b`) = 0",
        ),
        ("where b != 0 and 100 / b > 5", "WHERE", "(`b` <> 0) AND ((CASE WHEN `b` = 0"),
        # MySQL moves this one too, though not the one before it.
        (
            "inner join t on t.id == g.id\n    where t.b > 0 and 100 / g.b > 5",
            "WHERE",
            "(CASE WHEN `b` = 0",
        ),
    ],
)
def test_mysql_copies_a_test_that_can_fail_behind_those_before_it(
    tmp_path: Path, reader: str, clause: str, test: str
) -> None:
    """One of the keys alone follows a test of the groups in the HAVING."""
    sql = _read(
        tmp_path,
        f"table t:\n    from rows\n    select id, b\n{GROUPS}"
        f"table q:\n    from g\n    {reader}\n    select id = g.id, v = g.v\n",
    )
    assert _clause(sql, "g", clause).startswith(test)


def test_mysql_has_the_tests_of_the_keys_in_the_order_of_the_relations(
    tmp_path: Path,
) -> None:
    """MySQL moves both into the WHERE too, and that of the later relation first."""
    sql = _read(
        tmp_path,
        f"{GROUPS}table h:\n    from g\n    where a - 1 != 0\n    select id, b, v\n"
        "table q:\n    from h\n    where b * 2 > 1\n    select id, v\n",
    )
    assert _clause(sql, "g", "WHERE") == "((`a` - 1) <> 0) AND ((`b` * 2) > 1)"


@pytest.mark.parametrize(
    ("outputs", "test"),
    [
        ("a / b, r = rank() window(partition by a, b order by id)", "100 / a > 5"),
        ("100 / count(c)\n    group by a, b", "a * a > 5"),
    ],
)
def test_mysql_tests_what_cannot_fail_before_a_test_of_the_keys_that_can(
    tmp_path: Path, outputs: str, test: str
) -> None:
    value, _, group = outputs.partition("\n")
    first = "min(id)" if group else "id"
    sql = _read(
        tmp_path,
        f"table g:\n    from rows\n{group}\n    select a, b, first = {first}, v = {value}\n"
        f"table q:\n    from g\n    where {test} and b != 0\n    select first, v\n",
    )
    assert _clause(sql, "g", "WHERE").startswith("(`b` <> 0) AND (")


NAMED = (
    "table f:\n    from rows\n    select id, a, b\n"
    "table g:\n    from f\n    select id, i = id, a, b\n"
)
WINDOW = (
    NAMED + "table w:\n    from g\n    let o = a / b\n    select:\n"
    "        id\n        a\n        {}\n        u = a % b\n"
    "        n = count() window(partition by {})\n"
)
KEYS = (
    "table w:\n    from rows\n    let o = a / b\n    let r = a % b\n"
    "    group by id, a, o, r\n    select id, a, v = {}, u = r, n = count()\n"
)


@pytest.mark.parametrize(
    ("stored", "reader", "where"),
    [
        # The key is a second name of `id`, and the other one the value written again.
        (
            WINDOW.format("v = a / b", "i, a / b"),
            "where id < 50 and v > 1",
            "(`id` < 50) AND ([a / b] > 1)",
        ),
        (
            WINDOW.format("v = o", "+o, +i"),
            "where id < 50 and (v > 1 or id > 9)",
            "(`id` < 50) AND (([a / b] > 1) OR (`id` > 9))",
        ),
        (
            WINDOW.format("v = o", "o, a"),
            "where id < 50 and v > 1",
            "[a / b] > 1",
        ),
        # The key is the test in front in other words.
        (
            WINDOW.format("v = id in (1)\n        w = o", "o, not (id != 1)"),
            "where v and w > 1",
            "(`id` IN (1)) AND ([a / b] > 1)",
        ),
        # The first test asks for the failing values only behind another one.
        (
            WINDOW.format("v = o", "o, id, a % b"),
            "where (v + u if id < 50 else 0) > 1 and v > 1",
            "((CASE WHEN (`id` < 50) THEN ([a / b] + [a % b]) ELSE 0 END) > 1)"
            " AND ([a / b] > 1)",
        ),
        # MySQL tests this one in two parts, and only one of them reads the keys.
        (
            WINDOW.format("v = o", "o, id"),
            "where not (id > 50 or v + u < 2) and v > 1",
            "(NOT (`id` > 50)) AND ([a / b] > 1)",
        ),
        # The first test protects the second at zero. On the other rows,
        # the copy of the second can protect even that first computation.
        (
            WINDOW.format("v = o", "o, a, a % b"),
            "where v + u > 0 and 300 / a > 1",
            "((CASE WHEN (`a` = 0) THEN TRUE ELSE ([300 / a] > 1) END) AND "
            "(([a / b] + [a % b]) > 0)) AND ([300 / a] > 1)",
        ),
        (
            WINDOW.format("v = o", "o, a, a % b"),
            "where v + u > 0 and a * a > 1",
            "(`a` * `a`) > 1",
        ),
        # Groups compute a key for each row that the WHERE keeps.
        (
            KEYS.format("o"),
            "where (v > 1 or a > 9) and id < 50",
            "(`id` < 50) AND (([a / b] > 1) OR (`a` > 9))",
        ),
        (
            KEYS.format("+o"),
            "where (v > 1 or a > 9) and id < 50",
            "(`id` < 50) AND (((+[a / b]) > 1) OR (`a` > 9))",
        ),
        (
            KEYS.format("o"),
            "where 300 / id > 4 and v > 1 and u >= 0",
            "(([300 / id] > 4) AND ([a / b] > 1)) AND ([a % b] >= 0)",
        ),
        # The last query reads its groups in one more, which has the second test as its `having`.
        (
            KEYS.format("o"),
            "group by id, v\n    select id, v, m = count()\n    having 300 / id > 4 and v > 1",
            "([300 / id] > 4) AND ([a / b] > 1)",
        ),
        (
            WINDOW.format("v = o", "o, id, a"),
            "group by id, a, v\n    select id, v, m = count()\n"
            "    having 300 / id > 4 and v > 1 and 300 / a > 1",
            "(((CASE WHEN (`a` = 0) THEN TRUE ELSE ([300 / a] > 1) END) AND "
            "([300 / id] > 4)) AND ([a / b] > 1)) AND ([300 / a] > 1)",
        ),
        # That query tests `v` first, which computes nothing there but a quotient here.
        (
            WINDOW.format("v = o", "o, id, a"),
            "group by id, a, v\n    select id, v, m = count()\n"
            "    having 300 / id > 4 and not (v < 0) and 300 / a > 1",
            "(((CASE WHEN (`a` = 0) THEN TRUE ELSE ([300 / a] > 1) END) AND "
            "([300 / id] > 4)) AND (NOT ([a / b] < 0))) AND ([300 / a] > 1)",
        ),
    ],
)
def test_mysql_copies_the_tests_of_the_keys_in_the_order_of_the_reader(
    tmp_path: Path, stored: str, reader: str, where: str
) -> None:
    """MySQL pushes each of them to the rows by itself, behind the copies: a copy without one before
    it that MySQL pushes too would fail for a row that this one removes, as those that cannot fail
    would behind one that can (sweepo1/r2/d/sib2.py, 8.4.13.1)."""
    last = reader if "select" in reader else f"{reader}\n    select n"
    sql = _read(tmp_path, f"{stored}table q:\n    from w\n    {last}\n")
    found = _clause(sql, "w", "WHERE")
    for left, sign, right in (
        ("a", "/", "b"),
        ("a", "%", "b"),
        ("300", "/", "id"),
        ("300", "/", "a"),
    ):
        value = f"{sign.replace('/', 'DIV')} "
        found = re.sub(
            rf"\(CASE WHEN `{right}` = 0 AND `?{left}`? IS NOT NULL THEN [^/%]*? ELSE"
            rf" `?{left}`? {value}[^=]*? END\)",
            f"[{left} {sign} {right}]",
            found,
        )
    assert found == where


LIMITED = (
    "table f:\n    from rows\n    select id, a, b\n    order by id, a, b\n    limit 9\n"
)
SECOND = "table g:\n    from {}\n    select id, a, b, i = b\n"
OVER = (
    "table w:\n    from g\n    select:\n        id\n        a\n        i = {}\n"
    "        v = a / id\n        n = count() window(partition by {})\n"
)
HALF = "table h:\n    from w\n    where id < 50\n    select id, i, n\n"
BOTH = "from w\n    where id < 50 and 100 / i > 5\n    select id, n\n"
LATER = "from h\n    where 100 / i > 5\n    select id, n\n"
CHOICE = "(b if {}(a > 1 if id > 2 else True) else a)"


@pytest.mark.parametrize(
    ("relations", "reader"),
    [
        # MySQL has two columns for `b` in one relation over a table, and finds no key in `i`.
        (SECOND.format("rows") + OVER.format("i", "b"), BOTH),
        (LIMITED + SECOND.format("f") + OVER.format("i", "b"), BOTH),
        # An output computes the quotient only behind a test of its own.
        (
            SECOND.format("rows")
            + OVER.format("i\n        o = (100 / i if id < 50 else 0)", "b"),
            BOTH,
        ),
        # `not not x` is `x <> 0` to it.
        (
            SECOND.format("rows")
            + OVER.format(CHOICE.format(""), CHOICE.format("not not ")),
            BOTH,
        ),
        # A guard around the quotient reads `id`, which is no key.
        (SECOND.format("rows") + OVER.format("i", "i") + HALF, LATER),
        (
            SECOND.format("rows") + OVER.format("i", "i"),
            "from w\n    let r = rows\n    inner join r on r.id == w.id and w.id < 50\n"
            "    where 100 / w.i > 5\n    select id = w.id, n = w.n\n",
        ),
        # No guard holds a test of another table, but `i` is still a second name.
        (
            SECOND.format("rows") + OVER.format("i", "b"),
            "from w\n    let r = rows\n    inner join r on r.id == w.id\n"
            "    where r.b > 0 and 100 / w.i > 5\n    select id = w.id, n = w.n\n",
        ),
        # So it is in a relation above, which has no value that can fail.
        (
            SECOND.format("rows")
            + OVER.format("i", "i")
            + "table v:\n    from w\n    select id, i, j = i\n"
            "table m:\n    from v\n    select id, i, n = count() window(partition by j)\n",
            BOTH.replace("from w", "from m"),
        ),
    ],
)
def test_mysql_copies_no_test_that_can_fail_without_the_one_before_it(
    tmp_path: Path, relations: str, reader: str
) -> None:
    """Where MySQL leaves the test in the reader, a copy would fail for a row that the test before
    it removes (sweepo1-check2/repro.txt, 8.4.13.1)."""
    sql = _read(tmp_path, f"{relations}table q:\n    {reader}")
    assert _clause(sql, "w", "WHERE") == ""


def test_mysql_copies_a_test_that_can_fail_behind_the_one_of_an_earlier_query(
    tmp_path: Path,
) -> None:
    sql = _read(
        tmp_path,
        f"{SECOND.format('rows')}{OVER.format('i', 'b, id')}{HALF}table q:\n    {LATER}",
    )
    assert _clause(sql, "w", "WHERE").startswith("(`id` < 50) AND ((CASE WHEN `i` = 0")


@pytest.mark.parametrize(
    "condition",
    [
        "let r = rows\n    inner join r on rows.b == r.id",
        "let r = rows\n    left join r on rows.b == r.id\n    where r.id > 0",
        "where any(r.id == rows.b for r in rows)",
        "where not any(r.id == rows.b for r in rows)",
    ],
)
def test_mysql_tests_a_partition_key_after_the_join_below_the_window(
    tmp_path: Path, condition: str
) -> None:
    """The merged WHERE can divide by zero before the JOIN removes the row."""
    lines = (
        f"table f:\n    from rows\n    {condition}\n"
        "    select id = rows.id, a = rows.a, b = rows.b, other = rows.a\n"
        "table g:\n    from f\n    select id, a, b, other\n"
    )
    window = (
        "table w:\n    from g\n    select:\n        id\n        a\n"
        "        v = a / b\n        rest = a % b\n"
        "        n = count() window(partition by other / b, a)\n"
    )
    reader = "table q:\n    from w\n    where v > 1\n    select id, n\n"
    sql = _read(tmp_path, lines + window + reader)
    assert _clause(sql, "f", "LIMIT") == "18446744073709551615"
    assert " DIV " in _clause(sql, "w", "WHERE")
    assert " DIV " in sql and " % " in sql
    safe = _read(tmp_path, lines + window + reader.replace("v > 1", "a > 1"))
    assert _clause(safe, "f", "LIMIT") == ""
    # The input must keep both the values and the faults of its original projections.
    for extra in ('"literal"', "rows.a / rows.b", "1 / 0 if rows.id > 9 else 0"):
        unsafe = lines.replace("other = rows.a", f"other = rows.a, spare = {extra}")
        assert _clause(_read(tmp_path, unsafe + window + reader), "f", "LIMIT") == ""


@pytest.mark.parametrize(
    "value",
    ["1 / 0 if id > 9 else 0", "id + 1", "id"],
)
def test_mysql_stores_no_failing_output_before_the_filter_above_a_join(
    tmp_path: Path, value: str
) -> None:
    """Storing f would compute spare even for the largest Int, which g discards."""
    sql = _read(
        tmp_path,
        f"table z:\n    from rows\n    select id, a, b, spare = {value}\n"
        "table f:\n    from z\n    let r = rows\n    inner join r on z.b == r.id\n"
        "    select id = z.id, a = z.a, b = z.b, other = z.a, spare = z.spare\n"
        "table g:\n    from f\n    where id < 10\n    select id, a, b, other, spare\n"
        "table w:\n    from g\n    select:\n        id\n        spare\n"
        "        v = a / b\n        rest = a % b\n"
        "        n = count() window(partition by other / b, a)\n"
        "table q:\n    from w\n    where v > 1\n    select id, n, spare\n",
    )
    assert _clause(sql, "f", "LIMIT") == (
        "18446744073709551615" if value == "id" else ""
    )
    assert "`id` < 10" in _clause(sql, "g", "WHERE")


def test_mysql_tests_a_partition_column_before_a_division_in_the_window_key(
    tmp_path: Path,
) -> None:
    """QUALIFY can protect the key even with derived_condition_pushdown off."""
    window = (
        "table g:\n    from rows\n    select id, a, b, i = id, j = id\n"
        "table q:\n    from g\n    select:\n        id\n        i\n"
        "        v = a / b\n        rest = a % b\n"
        "        n = count() window(partition by j, a / b)\n"
        "    qualify i < 10 and v > 1\n"
    )
    sql = _read(tmp_path, window)
    assert "\nWHERE `i` < 10\n" in sql
    assert "(`__pietto_qualify_0` < 10) AND (`v` > 1)" in sql
    # The test must exclude whole partitions of every window and cannot
    # bypass an earlier failure or bring a failing projection forward.
    for other in (
        window.replace("j, a / b", "a / b"),
        window.replace("i < 10 and v > 1", "v > 1 and i < 10"),
        window.replace("v > 1", "rank() window(order by id) < 4"),
        window.replace(
            "    qualify", "        m = count() window(partition by b)\n    qualify"
        ),
        window.replace("i = id", "i = id + 1").replace("by j,", "by i,"),
    ):
        assert _read(tmp_path, other).count("\nWHERE") == 1


def test_mysql_tests_a_plain_group_key_before_computing_another_key(
    tmp_path: Path,
) -> None:
    groups = (
        "table q:\n    from rows\n    let v = a / b\n    group by id, v\n"
        "    select id, v, n = count()\n    having {}\n"
    )
    sql = _read(tmp_path, groups.format("id < 50"))
    assert "\nWHERE `id` < 50\n" in sql
    assert "HAVING\n    `id` < 50" in sql
    for test in ("max(b) > 0", "id < 50 or count() > 2"):
        assert (
            "\nWHERE "
            not in _read(tmp_path, groups.format(test)).split("GROUP BY", 1)[0]
        )


@pytest.mark.parametrize("grouped", [True, False])
def test_mysql_preserves_zero_in_a_test_before_another_key(
    tmp_path: Path, grouped: bool
) -> None:
    key = (
        "    group by id, v\n    select id, v, n = count()\n"
        if grouped
        else "    select id, v, n = count() window(partition by id, v)\n"
    )
    groups = "table g:\n    from rows\n    let v = a / b\n" + key
    reader = (
        "table q:\n    from g\n    where v > 1 and 300 / id > 4\n    select id, n\n"
    )
    sql = _read(tmp_path, groups + reader)
    where = _clause(sql, "g", "WHERE")
    assert "CASE WHEN (`id` = 0) THEN TRUE ELSE " in where
    assert where.index("300 DIV ") < where.index("`a` DIV ")
    # A numerator read from the row could itself overflow on division.
    other = _read(tmp_path, groups + reader.replace("300 / id", "id / id"))
    assert "THEN TRUE ELSE " not in _clause(other, "g", "WHERE")


def test_mysql_keeps_zero_for_the_reader_of_a_correlated_window(
    tmp_path: Path,
) -> None:
    """A copy can exclude a partition, but the original decides on a zero divisor."""
    window = (
        "table g:\n    from rows\n    select id, i = a, a, b, j = b\n"
        "table w:\n    from g\n    select:\n        id\n        i\n        j\n"
        "        v = a / b\n        n = count() window(partition by b, a)\n"
    )
    reader = (
        "table q:\n    from rows\n    where any(e.id == rows.id and 300 / e.i > 4"
        " and 100 / e.j > 5{} for e in w)\n    select id\n"
    )
    for test in ("", " and e.v > 2"):
        sql = _read(tmp_path, window + reader.format(test))
        copied = _clause(sql, "w", "WHERE")
        assert copied.startswith("CASE WHEN (`i` = 0) THEN TRUE ELSE ")
        assert "300 DIV " in copied and "100 DIV " not in copied
        assert "100 DIV " in sql and " AS `v`" in sql
        assert (".`v` > 2" in sql) == bool(test)
    other = reader.format("").replace("300 / e.i", "e.id / e.i")
    assert _clause(_read(tmp_path, window + other), "w", "WHERE") == ""
    earlier = reader.format("").replace("e.id == rows.id", "e.id / e.j == rows.id")
    assert _clause(_read(tmp_path, window + earlier), "w", "WHERE") == ""


@pytest.mark.parametrize("function", ["min", "max"])
def test_mysql_tests_a_whole_partition_by_its_integer_key(
    tmp_path: Path, function: str
) -> None:
    window = (
        "table g:\n    from rows\n    select id, a, b, i = b\n"
        "table w:\n    from g\n    select:\n        id\n        b\n"
        "        v = a / b\n"
        f"        x = {function}(b) window(partition by {{}})\n"
        "table q:\n    from w\n    where x > 0 and 100 / b > 5\n    select id, v\n"
    )
    sql = _read(tmp_path, window.format("i"))
    assert _clause(sql, "w", "WHERE").startswith("(`b` > 0) AND ")
    assert f"{function.upper()}(`b`) OVER" in sql
    for keys in ("a", "i, a / i", "i order by id"):
        assert "`b` > 0" not in _clause(
            _read(tmp_path, window.format(keys)), "w", "WHERE"
        )
    # The constant division in the conditional only runs for a discarded row.
    guarded = (
        window.format("i")
        .replace("a / b", "a / id")
        .replace("x > 0 and 100 / b > 5", "id < 10 and x > (1 / 0 if x == 0 else 0)")
    )
    sql = _read(tmp_path, guarded)
    assert _clause(sql, "w", "WHERE") == ""
    assert "1 DIV " in sql


def test_mysql_leaves_the_tests_of_a_reader_where_no_output_can_fail(
    tmp_path: Path,
) -> None:
    groups = GROUPS.replace("a / b", "a + b")
    sql = _read(
        tmp_path, f"{groups}table q:\n    from g\n    where m != 0\n    select id, v\n"
    )
    assert "HAVING" not in sql


def test_mysql_computes_an_output_of_groups_only_where_they_go_into_an_asof_join(
    tmp_path: Path,
) -> None:
    """Such a JOIN finds the latest row of a source, and each group finds its own."""
    sql = _read(
        tmp_path,
        "shape Price:\n    b: Int\n    d: Date\n    key = unique(b, d)\n"
        f'source prices: Price = mysql.table("app.prices")\n{GROUPS}'
        "table q:\n    from g\n    asof left join prices on g.b == prices.b and g.d >= prices.d\n"
        "    where g.m != 0\n    select id = g.id, v = g.v\n",
    )
    assert _clause(sql, "g", "HAVING") == "MAX(`b`) <> 0"


def test_mysql_copies_no_test_that_reads_a_relation(tmp_path: Path) -> None:
    """MySQL can refuse to read a relation a second time."""
    sql = _read(
        tmp_path,
        "table t:\n    from rows\n    select id\n"
        "table g:\n    from rows\n    let e = any(t.id == rows.id for t in t)\n"
        "    group by e, a, b\n    select id = min(id), e, v = a / b\n"
        "table q:\n    from g\n    where e\n    select id\n",
    )
    assert _clause(sql, "g", "WHERE") == _clause(sql, "g", "HAVING") == ""


def test_mysql_tests_the_one_group_of_no_key(tmp_path: Path) -> None:
    sql = _read(
        tmp_path,
        "table g:\n    from rows\n    select s = sum(b), v = 100 / sum(b)\n"
        "table q:\n    from g\n    where s != 0\n    select v\n",
    )
    assert _clause(sql, "g", "HAVING") == "COALESCE(SUM(`b`), 0) <> 0"


def test_mysql_computes_a_value_in_a_having_behind_the_test_before_it(
    tmp_path: Path,
) -> None:
    """MySQL computes what holds no aggregate before the whole HAVING."""
    sql = _read(
        tmp_path,
        "table q:\n    from rows\n    group by a, b\n"
        "    select a, b, n = count(), v = a / b\n    having b != 0 and v >= 1\n",
    )
    having = sql.partition("\nHAVING\n")[2]
    assert having.startswith("    (MIN(`b`) <> 0) AND ((CASE WHEN MIN(`b`) = 0")
    assert "`b`" not in having.replace("MIN(`b`)", "")


@pytest.mark.parametrize(
    ("value", "having", "protects"),
    [
        ("100 / sum(b)", "sum(b) != 0 and v >= 1", "(COALESCE(SUM(`b`), 0) <> 0) AND "),
        ("100 / count(c)", "count(c) > 0 and v >= 1", "(COUNT(`c`) > 0) AND "),
        (
            "a / b",
            "max(b) != 0 and v >= 1 and n > 2",
            "((COUNT(*) > 2) AND (MAX(`b`) <> 0)) AND ",
        ),
        # Both can fail, and stand in the order of the author.
        (
            "100 / (max(b) - min(b))",
            "max(b) - min(b) != 0 and v >= 1",
            "((MAX(`b`) - MIN(`b`)) <> 0) AND ",
        ),
        # One that computes nothing protects it from behind too.
        (
            "100 / sum(b)",
            "v >= 1 and n > 2 and sum(b) != 0",
            "((COUNT(*) > 2) AND (COALESCE(SUM(`b`), 0) <> 0)) AND ",
        ),
    ],
)
def test_mysql_keeps_a_test_of_a_split_having_before_the_value_that_it_protects(
    tmp_path: Path, value: str, having: str, protects: str
) -> None:
    """The query over the groups has each test that computes, itself or by an output."""
    sql = _read(
        tmp_path,
        "table q:\n    from rows\n    group by a, b\n"
        f"    select a, b, n = count(), v = {value}\n    having {having}\n",
    )
    assert _clause(sql, "$groups$q", "HAVING").startswith(f"IF({protects}")


def test_mysql_tests_a_key_of_a_split_having_before_the_value_that_it_protects(
    tmp_path: Path,
) -> None:
    sql = _read(
        tmp_path,
        "table q:\n    from rows\n    group by a, b\n"
        "    select a, b, n = count(), v = 100 / b\n    having abs(b) > 0 and v >= 1\n",
    )
    assert _clause(sql, "$groups$q", "WHERE") == "ABS(`b`) > 0"
    assert _clause(sql, "$groups$q", "HAVING") == ""


COUNTS = (
    "table g:\n    from rows\n    group by a, b\n"
    "    select a, b, id = min(id), m = max(c), n = count(c){}\n"
)


@pytest.mark.parametrize(
    ("outputs", "reader", "having"),
    [
        # A copy, and then a value that a None before it kept from being computed.
        (
            ", v = 100 / count(c)",
            "    from g\n    where m > 1 and v > 5\n",
            "(MAX(`c`) > 1) AND ((CASE WHEN COUNT(`c`) = 0",
        ),
        # The other test protects the value, also where the reader has it behind.
        (
            ", v = 100 / count(c)",
            "    from g\n    where v > 5 and m > 1\n",
            "(MAX(`c`) > 1) AND ((CASE WHEN COUNT(`c`) = 0",
        ),
        # The None is in the test of the value itself, which protects nothing else.
        (
            ", v = 100 / max(b)",
            "    from g\n    where n >= 0 and v > 1 and 100 / n > 10\n",
            "((COUNT(`c`) >= 0) AND ((CASE WHEN MAX(`b`) = 0",
        ),
        # An author's `having` takes the tests of the reader as a copy does.
        (
            ", k = count()\n    having k > 1",
            "    from g\n    where m > 1 and 100 / n > 10\n",
            "((COUNT(*) > 1) AND (MAX(`c`) > 1)) AND ((CASE WHEN COUNT(`c`) = 0",
        ),
        (
            "\n    having m > 1 and 100 / n > 10",
            "    from g\n    where m > 1\n",
            "((MAX(`c`) > 1) AND (MAX(`c`) > 1)) AND ((CASE WHEN COUNT(`c`) = 0",
        ),
        # The one that fails is the author's own, behind a None of its own.
        (
            ", v = 100 / count(c)\n    having m > 1 and v > 5",
            "    from g\n    where n > 2\n",
            "(COUNT(`c`) > 2) AND ((MAX(`c`) > 1) AND ((CASE WHEN COUNT(`c`) = 0",
        ),
        # An overflow is a failure too, and comes last.
        (
            ", k = count()\n    having k > 1",
            "    from g\n    where n * 2 > 1 and m > 1\n",
            "((COUNT(*) > 1) AND (MAX(`c`) > 1)) AND ((COUNT(`c`) * 2) > 1)",
        ),
        (
            ", v = 100 / count(c)",
            "    from t\n    where any(g.id == t.id and g.m > 1 and g.v > 5 for g in g)\n",
            "(MAX(`c`) > 1) AND ((CASE WHEN COUNT(`c`) = 0",
        ),
        (
            ", v = 100 / count(c)",
            "    from t\n    inner join g on t.id == g.id and g.m > 1\n    where g.v > 5\n",
            "(MAX(`c`) > 1) AND ((CASE WHEN COUNT(`c`) = 0",
        ),
        # MySQL moves each test, whatever stands before it, and a None ends none of them there.
        (
            ", v = 100 / count(c)",
            "    from t\n    inner join g on t.id == g.id\n"
            "    where g.m > 1 and 100 / g.id > 10 and g.v > 5\n",
            "((MAX(`c`) > 1) AND ((CASE WHEN MIN(`id`) = 0",
        ),
        (
            ", v = 100 / count(c)",
            "    from t\n    where any(g.id == t.id and g.m > 1 and 100 / g.id > 10 and g.v > 5"
            " for g in g)\n",
            "((MAX(`c`) > 1) AND ((CASE WHEN MIN(`id`) = 0",
        ),
        (
            ", v = 100 / count(c)",
            "    from t\n    let h = t\n    where any(g.id == t.id and g.m > 1"
            " and 100 / g.id > 10 and g.v > 5 for g in g)\n    inner join h on h.id == t.id\n",
            "((MAX(`c`) > 1) AND ((CASE WHEN MIN(`id`) = 0",
        ),
        # It makes an antijoin of a `not any` in a `where` alone.
        (
            ", v = 100 / count(c)",
            "    from t\n    where t.id == 1 or not any(g.id == t.id and g.m > 1"
            " and 100 / g.id > 10 and g.v > 5 for g in g)\n",
            "((MAX(`c`) > 1) AND ((CASE WHEN MIN(`id`) = 0",
        ),
        # MySQL computes what holds no aggregate before the whole HAVING.
        (
            ", v = 100 / count(c)",
            "    from g\n    where v < 9 or a * 2 > 1\n",
            "((CASE WHEN COUNT(`c`) = 0 AND 100 IS NOT NULL THEN"
            " CAST(9223372036854775807 AS SIGNED) + CAST(5 AS SIGNED) ELSE"
            " 100 DIV CAST(COUNT(`c`) AS DECIMAL(65, 0)) END) < 9) OR ((MIN(`a`) * 2) > 1)",
        ),
        # A test of the reader that can only overflow comes after the author's own.
        (
            ", v = 100 / count(c)\n    having n < 9 and v > 5",
            "    from g\n    where m > 2 and n * n > 1\n",
            "((MAX(`c`) > 2) AND ((COUNT(`c`) < 9) AND ((CASE WHEN COUNT(`c`) = 0",
        ),
        # So it does after one of the reader that stands before it.
        (
            ", v = 100 / count(c)",
            "    from g\n    where v < 9 and n * n > 1\n",
            "((CASE WHEN COUNT(`c`) = 0",
        ),
        # MySQL makes an inner JOIN of this one, which no row without a match passes.
        (
            ", v = 100 / count(c)",
            "    from t\n    left join g on t.id == g.id\n    where g.m > 1 and g.v > 5\n",
            "(MAX(`c`) > 1) AND ((IF(COUNT(`c`) = 0",
        ),
        (
            ", v = 100 / count(c)",
            "    from t\n    full join g on t.id == g.id\n    where g.m > 1 and g.id * 2 > 1\n",
            "(MAX(`c`) > 1) AND ((MIN(`id`) * 2) > 1)",
        ),
    ],
)
def test_mysql_ends_a_having_at_a_none_before_the_tests_that_it_adds(
    tmp_path: Path, outputs: str, reader: str, having: str
) -> None:
    """Else it computes the next test too, also for a group that is out already."""
    of = "t" if "    from t\n" in reader else "g"
    sql = _read(
        tmp_path,
        f"table t:\n    from rows\n    select id\n{COUNTS.format(outputs)}"
        f"table q:\n{reader}    select id = {of}.id\n",
    )
    # A `having` that computes stands in a query over the groups.
    groups = "$groups$g" if "$groups$g" in sql else "g"
    found = _clause(sql, groups, "HAVING")
    assert found.startswith(f"IF({having}") and found.endswith(", TRUE, FALSE)")


@pytest.mark.parametrize(
    ("qualify", "having"),
    [
        (
            "m > 1 and 100 / n > 10 and r < 5",
            "IF(((COUNT(*) > 0) AND (MAX(`c`) > 1)) AND ((CASE WHEN COUNT(`c`) = 0",
        ),
        # MySQL adds no test of a rank or of a column that is no partition key.
        ("m > 1 and n > 2 and 100 / r > 5", "COUNT(*) > 0\n"),
        ("m > 1 and 100 / total > 10", "COUNT(*) > 0\n"),
    ],
)
def test_mysql_copies_the_tests_of_a_qualify_into_a_having_as_those_of_a_reader(
    tmp_path: Path, qualify: str, having: str
) -> None:
    sql = _read(
        tmp_path,
        "table q:\n    from rows\n    group by a\n    select:\n"
        "        a\n        total = count()\n        m = max(c)\n        n = count(c)\n"
        "        r = rank() window(partition by m, n order by a)\n"
        f"    having total > 0\n    qualify {qualify}\n",
    )
    assert f"\nHAVING\n    {having}" in sql


def test_mysql_keeps_a_value_that_a_test_of_a_partition_key_protects(
    tmp_path: Path,
) -> None:
    """MySQL moves the test into the HAVING, and nothing may keep it from that."""
    sql = _read(
        tmp_path,
        "table q:\n    from rows\n    group by a\n    select:\n"
        "        a\n        n = count()\n        m = max(b)\n        v = 100 / max(b)\n"
        "        r = rank() window(partition by m order by a)\n"
        "    having n > 0\n    qualify m != 0 and m + 1 > 0 and r < 5\n",
    )
    assert (
        "\nHAVING\n    IF(((COUNT(*) > 0) AND (MAX(`b`) <> 0)) AND ((MAX(`b`) + 1) > 0), TRUE, FALSE)"
        in sql
    )
    assert EVERY_ROW not in sql


def test_mysql_copies_a_test_of_the_keys_before_one_that_can_fail(
    tmp_path: Path,
) -> None:
    sql = _read(
        tmp_path,
        COUNTS.format(", k = count()\n    having k > 1")
        + "table q:\n    from g\n    where a == 5 and m > 1 and 100 / n > 10\n    select id\n",
    )
    assert _clause(sql, "g", "WHERE") == "`a` = 5"
    assert _clause(sql, "g", "HAVING").startswith("IF((")


@pytest.mark.parametrize(
    ("having", "test", "where"),
    [
        ("a > 1", "5 / g.a >= 0", "`a` > 1"),
        ("a < 9 and n > 0", "g.a * g.a > 1", "`a` < 9"),
        # One that can fail itself, only where no test of the groups stands before it.
        ("w > 2 and n > 0", "5 / (g.a - 7) != 9", "(CASE WHEN `a` = 0"),
        ("n > 0 and w > 2", "5 / (g.a - 7) != 9", ""),
        # The test of the reader computes this one too.
        ("n > 0 and u != 0", "5 / (g.a - 7) != 9", "(`a` - 7) <> 0"),
        ("a > 1", "g.a < 9", ""),
        ("a > 1", "5 / g.n >= 0", ""),
    ],
)
@pytest.mark.parametrize("value", ["", ", v = 100 / count(c)"])
@pytest.mark.parametrize(
    "reader",
    [
        "    from g\n    where {}\n",
        "    from t\n    inner join g on t.id == g.id\n    where {}\n",
        "    from t\n    where any(g.id == t.id and {} for g in g)\n",
    ],
)
def test_mysql_tests_the_keys_in_the_where_before_a_test_that_it_moves_there(
    tmp_path: Path, having: str, test: str, where: str, value: str, reader: str
) -> None:
    """Whether or not the relation has a copy of that test, or a value that can fail."""
    of = "t" if "    from t\n" in reader else "g"
    value += ", w = 10 / a" * ("w" in having) + ", u = a - 7" * ("u" in having)
    sql = _read(
        tmp_path,
        "table t:\n    from rows\n    select id\n"
        f"{COUNTS.format(value)}    having {having}\n"
        f"table q:\n{reader.format(test)}    select id = {of}.id\n",
    )
    found = _clause(sql, "g", "WHERE")
    # A plain test of a key protects the value too.
    copies = {"`a` < 9"} if test == "g.a < 9" and value else {""}
    if where:
        assert found.lstrip("(").startswith(where.lstrip("("))
    else:
        assert found in copies


@pytest.mark.parametrize(
    ("outputs", "reader"),
    [
        # No test can fail, or MySQL has no HAVING to add one to.
        (", v = 100 / count(c)", "    from g\n    where m > 1\n"),
        (", k = count()\n    having k > 1", "    from g\n    where m > 1 and n > 2\n"),
        ("", "    from g\n    where m > 1 and 100 / n > 10\n"),
        # It moves none on a key into the HAVING, and none past a second read.
        (
            ", k = count()\n    having k > 1",
            "    from g\n    where a > 1 and 100 / b > 10\n",
        ),
        (
            ", k = count()\n    having k > 1",
            "    from g\n    where m > 1 and 100 / n > 10 and any(h.id == g.id for h in g)\n",
        ),
        # Nor into one with a `qualify`, which ends in a LIMIT.
        (
            ", k = count(), r = rank() window(partition by m, n order by a)\n"
            "    having k > 1\n    qualify r < 3",
            "    from g\n    where 100 / n > 10\n",
        ),
        # It computes what an aggregate reads for each row, with or without the test.
        (", s = sum(a * b)\n    having s > 1", "    from g\n    where m > 1\n"),
    ],
)
def test_mysql_keeps_a_plain_having_where_none_of_its_tests_can_fail(
    tmp_path: Path, outputs: str, reader: str
) -> None:
    of = "t" if "    from t\n" in reader else "g"
    sql = _read(
        tmp_path,
        f"table t:\n    from rows\n    select id\n{COUNTS.format(outputs)}"
        f"table q:\n{reader}    select id = {of}.id\n",
    )
    assert not _clause(sql, "g", "HAVING").startswith("IF(")


@pytest.mark.parametrize(
    "total", ["sum(c * c)", "sum(x * x)", "Decimal(sum(b), 12, 2)"]
)
@pytest.mark.parametrize(
    "reader",
    [
        "    inner join g on t.id == g.id\n    where g.m > 0\n",
        "    inner join g on t.id == g.id and g.m > 0\n",
        "    left join g on t.id == g.id and g.m > 0\n",
        "    where any(g.id == t.id and g.m > 0 and g.v > 1 for g in g)\n",
    ],
)
def test_mysql_copies_a_test_of_a_checked_total_that_the_groups_compute_anyway(
    tmp_path: Path, reader: str, total: str
) -> None:
    """Its check can fail, but not for the copy alone."""
    sql = _read(
        tmp_path,
        "table t:\n    from rows\n    select id\n"
        "table g:\n    from rows\n    group by a, b\n"
        f"    select id = min(id), m = {total}, v = a / b\n"
        f"table q:\n    from t\n{reader}    select id = t.id\n",
    )
    assert _clause(sql, "g", "HAVING") != ""


@pytest.mark.parametrize(
    ("tests", "having"),
    [
        # `100 / g.n > 10` can fail and follows the condition between the two; it protects `v`.
        ("100 / g.n > 10 and g.v > 5 and g.m > 1", "MAX(`c`) > 1"),
        # An overflow is a failure too, but not that of a key, which each row has.
        ("g.v < 9 and g.n * g.n > 1", ""),
        ("g.v < 9 and g.j > 1 and g.m > 1", "MAX(`c`) > 1"),
        ("g.n * g.n > 1 and g.m > 1", "MAX(`c`) > 1"),
    ],
)
@pytest.mark.parametrize(
    "reader",
    [
        "    from t\n    where not any(g.id == t.id and {} for g in g)\n",
        "    from t\n    let u = t\n    where not any(g.id == t.id and {} for g in g)\n"
        "    inner join u on u.id == t.id\n",
        "    from t\n    left join g on t.id == g.id and {}\n",
    ],
)
def test_mysql_leaves_a_test_that_can_fail_where_it_does_not_move_it(
    tmp_path: Path, tests: str, having: str, reader: str
) -> None:
    sql = _read(
        tmp_path,
        "table t:\n    from rows\n    select id\n"
        "table g:\n    from rows\n    let j = a * 2\n    group by j, b\n"
        "    select j, id = min(id), m = max(c), n = count(c), v = 100 / sum(b)\n"
        f"table q:\n{reader.format(tests)}    select id = t.id\n",
    )
    assert _clause(sql, "g", "HAVING") == having
    assert _clause(sql, "g", "WHERE") == ("(`a` * 2) > 1" if "g.j" in tests else "")


@pytest.mark.parametrize(
    ("reader", "moves"),
    [
        ("    from h\n    select id\n", True),
        ("    from t\n    where any(h.id == t.id for h in h)\n    select id\n", True),
        ("    from t\n    inner join h on h.id == t.id\n    select id = t.id\n", True),
        # MySQL merges `h` into an antijoin, or into the table of an outer JOIN.
        (
            "    from t\n    where not any(h.id == t.id for h in h)\n    select id\n",
            False,
        ),
        (
            "    from t\n    let u = t\n    where not any(h.id == t.id for h in h)\n"
            "    inner join u on u.id == t.id\n    select id = t.id\n",
            False,
        ),
        ("    from t\n    left join h on h.id == t.id\n    select id = t.id\n", False),
        # It stores `k`, whose own tests it moves on from there.
        ("    from t\n    left join k on k.id == t.id\n    select id = t.id\n", True),
        # It moves nothing into what two places read, also through another relation.
        (
            "    from h\n    let i = h\n    inner join i on i.id == h.id\n    select id = h.id\n",
            False,
        ),
    ],
)
def test_mysql_moves_a_test_of_a_relation_that_it_merges_from_the_place_of_that(
    tmp_path: Path, reader: str, moves: bool
) -> None:
    """The groups have a test behind the condition of a JOIN where MySQL computes it anyway."""
    sql = _read(
        tmp_path,
        "table t:\n    from rows\n    select id\n"
        f"{COUNTS.format(', v = 100 / count(c)')}"
        "table h:\n    from g\n    let u = t\n    inner join u on u.id == g.id\n"
        "    where 100 / g.id > 10\n    select id = g.id\n"
        "table k:\n    from h\n    group by id\n    select id, n = count()\n"
        f"table q:\n{reader}",
    )
    assert ("MIN(`id`) = 0" in _clause(sql, "g", "HAVING")) is moves


def test_mysql_computes_no_test_of_a_having_before_the_join_below_it(
    tmp_path: Path,
) -> None:
    """It leaves the test there, and `100 / n` then fails for no group that finds no row."""
    sql = _read(
        tmp_path,
        "table t:\n    from rows\n    select id\n"
        f"{COUNTS.format(', v = 100 / count(c)')}"
        "table h:\n    from g\n    select id, w = 100 / n\n"
        "table q:\n    from h\n    inner join t on t.id == h.id\n"
        "    group by h.w\n    select w = h.w, k = count()\n    having w > 3\n",
    )
    assert _clause(sql, "g", "HAVING") == ""


def test_mysql_leaves_tests_too_large_for_a_copy_to_the_server(tmp_path: Path) -> None:
    """Without some of them the relation would compute a value that these protect."""
    tests = " and ".join(f"n != {value}" for value in range(100))
    sql = _read(
        tmp_path,
        COUNTS.format(", v = 100 / count(c)")
        + f"table q:\n    from g\n    where m > 1 and {tests} and v > 5\n    select id\n",
    )
    assert "HAVING" not in sql


def test_mysql_copies_a_test_of_many_literals(tmp_path: Path) -> None:
    values = ", ".join(str(value) for value in range(1, 400))
    sql = _read(
        tmp_path,
        f"{GROUPS}table q:\n    from g\n    where m in ({values})\n    select id, v\n",
    )
    assert _clause(sql, "g", "HAVING").startswith("MAX(`b`) IN (1, 2, ")


def test_mysql_copies_no_long_list_into_each_relation_of_a_chain(
    tmp_path: Path,
) -> None:
    values = ", ".join(str(value) for value in range(1, 1500))
    sql = _read(
        tmp_path,
        f"{GROUPS}table h:\n    from g\n    where m not in ({values})\n"
        "    group by a, b, m\n    select a, b, m, n = count(), v = a / b\n"
        f"table q:\n    from h\n    where m not in ({values})\n    select a, v\n",
    )
    assert _clause(sql, "h", "WHERE").count("NOT IN") == 2
    assert _clause(sql, "g", "HAVING") == ""


def test_mysql_computes_an_output_of_groups_only_where_a_limit_keeps_them(
    tmp_path: Path,
) -> None:
    """MySQL sorts the groups with the parts that hold no aggregate already computed."""
    groups = (
        "table q:\n    from rows\n    group by a, b\n"
        "    select a, b, n = count(), v = a / b\n    order by a, b\n"
    )
    assert "MIN(`a`) DIV CAST(MIN(`b`) AS DECIMAL(65, 0))" in _read(
        tmp_path, f"{groups}    limit 2\n"
    )


@pytest.mark.parametrize(
    ("value", "computed"),
    [
        ("100 / b if min(id) > 0 else 7", "100 DIV CAST(MIN(`b`) AS"),
        ("count() if b == 0 else 100 / b", "100 DIV CAST(MIN(`b`) AS"),
        ("count() > 5 and 100 / b > 1", "100 DIV CAST(MIN(`b`) AS"),
        ("coalesce(max(id), 100 / b)", "100 DIV CAST(MIN(`b`) AS"),
        # It makes one AND of these three, and computes each alone.
        ("b != 0 and 100 / b > 1 and count() > 5", "100 DIV CAST(MIN(`b`) AS"),
        ("b == 0 or 100 / b > 1 or count() > 5", "100 DIV CAST(MIN(`b`) AS"),
        ("0 < b < 100 / b and count() > 5", "100 DIV CAST(MIN(`b`) AS"),
        (
            "not (b == 0 or 100 / b > 1) and count() > 5",
            "100 DIV CAST(MIN(`b`) AS",
        ),
        (
            "1 if b != 0 and 100 / b > 1 and count() > 5 else 0",
            "100 DIV CAST(MIN(`b`) AS",
        ),
        (
            "rank() window(order by b != 0 and 100 / b > 1 and count() > 5)",
            "100 DIV CAST(MIN(`b`) AS",
        ),
        # MySQL computes a value without an aggregate as a whole, its test first.
        ("100 / b if b != 0 else 7", "100 DIV CAST(`b` AS"),
        ("(b == 0 or 100 / b > 1) and count() > 5", "100 DIV CAST(`b` AS"),
        # No test of the group leaves this one out.
        ("100 / b + (1 if count() > 5 else 0)", "100 DIV CAST(`b` AS"),
    ],
)
def test_mysql_computes_a_part_of_an_output_only_where_a_test_of_the_group_asks_for_it(
    tmp_path: Path, value: str, computed: str
) -> None:
    """MySQL computes a part without an aggregate before the CASE that holds it."""
    sql = _read(
        tmp_path,
        f"table q:\n    from rows\n    group by a, b\n    select a, b, n = count(), v = {value}\n",
    )
    assert computed in sql


def test_mysql_reads_a_key_that_it_hides_by_an_aggregate(tmp_path: Path) -> None:
    """MySQL computes an ANY_VALUE before the HAVING."""
    sql = _read(
        tmp_path,
        "shape Keyed:\n    id: Int\n    a: Int\n    b: Int\n    key = unique(id)\n"
        'source keyed: Keyed = mysql.table("app.keyed")\n'
        "table q:\n    from keyed\n    group by b\n"
        "    select b, v = sum(a) + 100 / b\n    having min(b) > 0\n",
    )
    assert "COALESCE(`b`, `b`)" in sql
    assert "100 DIV CAST(MIN(`b`) AS DECIMAL(65, 0))" in sql


OF_JOIN = "    from rows\n    let o = rows\n    inner join o on o.id == rows.id\n"
OF_TWO = "    where o.b > rows.b\n"


def test_mysql_sorts_by_a_value_without_a_guard(tmp_path: Path) -> None:
    """MySQL can sort `rows` by the key before it joins `o`, but tests `rows` first."""
    sql = _read(
        tmp_path,
        f"table q:\n{OF_JOIN}    where o.b > rows.b and rows.b != 0\n"
        "    select rows.id\n    order by rows.a / rows.b\n",
    )
    # Its order says where a NULL stands too, and so reads the value twice.
    assert sql.count("CASE WHEN `rows`.`b` = 0 AND ") == sql.count("CASE WHEN") == 2
    assert "ORDER BY\n    (CASE WHEN `rows`.`b` = 0 AND " in sql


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
        ("select id, v\n    order by id, v\n    limit 5", False),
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


@pytest.mark.parametrize("value", ("a / b", "c / b", "round(c / b, 2)"))
def test_mysql_guards_a_key_in_the_groups_that_compute_it(
    tmp_path: Path, value: str
) -> None:
    sql = _read(
        tmp_path,
        f"table h:\n    from rows\n    let v = {value}\n    where id > 1\n    group by v\n"
        "    select v, n = count()\n"
        "table q:\n    from h\n    where v > 5\n    select n\n",
    )
    select, group = re.findall(r"CASE WHEN \(`id` > 1\) THEN .* ELSE NULL END", sql)
    assert select == group
    # MySQL finds the key by its SQL, which a CAST of the output would change.
    assert f"    {select} AS `v`,\n" in sql


@pytest.mark.parametrize(
    ("relations", "computed"),
    [
        (
            "table f:\n    from rows\n    select id, w = a / b\n"
            "table g:\n    from f\n    where id > 1\n    group by w\n"
            "    select id = min(id), v = w, n = sum(w)\n",
            [
                "COALESCE(SUM(`w`), 0) AS `n`",
                "    CASE WHEN (`id` > 1) THEN `w` ELSE NULL END\n)",
            ],
        ),
        (
            "table f:\n    from rows\n    select id, w = a / b\n"
            "table g:\n    from f\n    where id > 1\n    select:\n"
            "        id\n        v = w\n        n = sum(w) window(partition by w)\n",
            [
                "COALESCE(SUM(`w`) OVER (PARTITION BY"
                " (CASE WHEN (`id` > 1) THEN `w` ELSE NULL END)), 0) AS `n`"
            ],
        ),
    ],
)
def test_mysql_computes_what_groups_and_windows_read_without_a_case(
    tmp_path: Path, relations: str, computed: list[str]
) -> None:
    """MySQL has the rows of the WHERE when it computes the argument of an aggregate or window.
    The key of a window is written as the output that is that key."""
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
        "    order by id, v\n    limit 5\n"
    )
    sql = _read(tmp_path, relation + READER)
    assert "__pietto_kept" not in sql
    assert sql.count("CASE WHEN `b` = 0 AND ") == sql.count("CASE") > 0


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
    assert max(steps) <= 4 * min(steps)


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
    """A relation that a LIMIT keeps apart is stored, and MySQL stores `share`, a
    quotient of a Decimal without digits, with fewer digits than it computes: the chain
    beside it stays merged, and the relation that passes the node limit is refused."""
    source = (
        "shape Row:\n    id: Int\n    y: Float\n    p: Float\n    n: Int\n"
        "    cost: Decimal(10, 2)\n    fee: Decimal\n"
        'source rows: Row = mysql.table("app.rows")\n'
        "table t1:\n    from rows\n    select id, p, share = fee / id,"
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
    warned, *_, refused = run.json["diagnostics"]
    assert (warned["code"], refused["code"]) == ("PIE-S2114", "PIE-B1000")
    assert (
        f"RelationIR: t{most + 1}. Its SQL has more than 100000" in refused["message"]
    )


@pytest.mark.parametrize(
    ("carried", "whole"),
    [
        ("n", True),
        ('name if n > 1 else "b"', True),
        ("coalesce(cost / id, cost)", True),
        ("n * 1.0 / id", True),
        ("Float(n) * 0.5", True),
        # MySQL stores fewer digits of this than it computes.
        ("coalesce(fee / id, fee)", False),
        # Another collation than a column's beside it, and no type.
        ('"a" if n > 1 else "b"', False),
        ("None", False),
    ],
)
def test_mysql_stores_a_relation_of_a_long_chain_only_as_it_computes_it(
    tmp_path: Path, carried: str, whole: bool
) -> None:
    steps = 20
    source = (
        "shape Row:\n    id: Int\n    y: Float\n    p: Float\n    n: Int\n"
        "    name: Text\n    cost: Decimal(10, 2)\n    fee: Decimal\n"
        'source rows: Row = mysql.table("app.rows")\n'
        f"table t0:\n    from rows\n    select id, p, c = {carried}, r = y\n"
    )
    for n in range(1, steps):
        source += f"table t{n}:\n    from t{n - 1}\n    select id, p, c, r = r / p\n"
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")
    names = [item["name"] for item in run.json["artifacts"]]
    assert names == [f"t{n}" for n in range(steps if whole else 8)]
    limits = run.json["artifacts"][-1]["sql"].count("LIMIT 18446744073709551615")
    assert (limits > 0) == whole


def test_mysql_merges_a_quotient_that_a_chain_of_lets_reads(tmp_path: Path) -> None:
    """The first relation is not stored for the guards of the 26 quotients."""
    lets = "".join(
        f"    let b{n} = {f'b{n - 1}' if n > 1 else 'r'} / p\n" for n in range(1, 27)
    )
    source = (
        "shape Row:\n    id: Int\n    p: Float\n    n: Int\n"
        'source rows: Row = mysql.table("app.rows")\n'
        "table shares:\n    from rows\n    select id, p, r = Float(n) / id\n"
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
table beyond:
    from users
    let c = chained
    left join c on c.age == users.age
    let r = users
    inner join r on users.age == r.age
    select:
        age = users.age
        other = c.other
table latest:
    from users
    select age
    order by age
    limit 2
table tied:
    from users
    let x = users
    left join x on users.age == 3
    let r = latest
    inner join r on users.age == r.age
    select:
        age = users.age
        other = x.age
table free:
    from users
    where not any(l.age == users.age for l in latest)
    select age
table untested:
    from users
    where not any(z.age == 9 for z in users)
    select age
table held:
    from users
    let r = users
    inner join r on users.age == r.age
    where not any(o.age == r.age for o in untested)
    select:
        age = users.age
        other = r.age
table held_out:
    from users
    let r = users
    inner join r on users.age == r.age
    where not any(o.age == r.age for o in free)
    select:
        age = users.age
        other = r.age
table sevens:
    from users
    let x = users
    right join x on x.age == users.age
    let r = users
    inner join r on r.age == x.age
    select:
        seven = 7
        age = users.age
table grouped:
    from users
    group by age
    select age, n = count()
table tallied:
    from users
    let x = users
    left join x on users.age == 3
    let g = grouped
    inner join g on users.age == g.age
    select:
        age = users.age
        other = x.age
table joins_top:
    from users
    let g = grouped
    inner join g on g.age == users.age
    where any(z.age == users.age and not any(t.age == z.age for t in latest) for z in users)
    select:
        age = users.age
        n = g.n
"""
READ = "    select:\n        a = users.age\n"
LEFT = "    from users\n    let c = {}\n    left join c on c.age == users.age\n"
ANY = "    from users\n    where {}any(c.age == users.age{} for c in {})\n" + READ


def lefts(*names: str) -> str:
    """A query that reads each of these relations by a LEFT JOIN of its own."""
    return (
        "    from users\n"
        + "".join(
            f"    let c{i} = {name}\n    left join c{i} on c{i}.age == users.age\n"
            for i, name in enumerate(names)
        )
        + READ
    )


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
        # A test over a `not any` is a JOIN too: MySQL makes no antijoin of one that reads no
        # row, and joins the test over such a relation.
        pytest.param(ANY.format("", "", "held"), 1, id="any over a not any of no row"),
        pytest.param(ANY.format("not ", "", "held_out"), 1, id="any over an antijoin"),
        # Its LIMIT lets both reads of `joins_top` count one read of `grouped`.
        pytest.param(
            "    from users\n    let g = grouped\n    left join g on g.age == users.age\n"
            "    where any(c.age == users.age for c in joins_top)"
            " and not any(d.n == users.age for d in joins_top)\n" + READ,
            5,
            id="a stored relation that keeps its reads",
        ),
        # MySQL makes no JOIN beside `free` of the tests around the one that reads it, but it
        # would run it for each of their rows, as no key finds `age`.
        pytest.param(
            ANY.format("", " and any(d.age == c.age for d in free)", "users"),
            1,
            id="an antijoin in an any in the any",
        ),
        pytest.param(
            LEFT.format("chained") + "    let d = chained\n"
            "    left join d on d.age == users.age\n"
            "    let e = chained\n    left join e on e.age == users.age\n" + READ,
            4,
            id="three reads",
        ),
    ],
)
def test_mysql_computes_once_a_relation_that_it_would_run_again(
    tmp_path: Path, body: str, limits: int
) -> None:
    """MySQL 8.4.12 and 8.4.13 can return wrong rows where they run the SQL of a relation with an
    outer JOIN or a `not any` filter beside another JOIN, a required `any` among them, once
    per row of an outer JOIN or an `any` that reads it: such a relation ends in a LIMIT that keeps every
    row, as does each of two or more reads of it."""
    source = f"{SOURCE}{CHAINED}query result:\n{body}"
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    assert sql.count("\nLIMIT 18446744073709551615\n)") == limits


@pytest.mark.parametrize("case", keyed_antijoins.CASES)
def test_mysql_runs_the_antijoin_of_a_relation_again_only_by_a_key(
    tmp_path: Path, case: str
) -> None:
    """A relation whose only JOINs are the antijoins of a `not any` gives the right rows when
    MySQL runs it for each row of an `any` in an `any`, but reads a whole table each time where the
    `any` or the `not any` compares no declared key: then it ends in the LIMIT."""
    program, limits = keyed_antijoins.CASES[case]
    source = keyed_antijoins.SHAPES + program
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    assert sql.count("\nLIMIT 18446744073709551615\n)") == limits


@pytest.mark.parametrize("case", keyed_antijoins.TYPED)
def test_mysql_finds_a_row_by_a_declared_key_only_where_an_index_serves_the_types(
    tmp_path: Path, case: str
) -> None:
    """MySQL reads a whole table for each row where the SQL compares a key under a COLLATE or as a
    Float, so the relation then ends in the LIMIT."""
    source = keyed_antijoins.typed(case)
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    limits = keyed_antijoins.TYPED[case][1]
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
    relation holds, the `not any` compares with 0, so MySQL makes no antijoin of it."""
    body = ANY.format("", f" and {condition}", "users")
    run = cli_public.emit_sql(
        tmp_path, f"{SOURCE}query result:\n{body}", "mysql", "--format", "json"
    )

    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    assert sql.count(") <> 0)") == compared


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


PLACED = (
    "shape Reading:\n    id: Int\n    x: Float\n    k: Text\n    one = unique(id)\n"
    'source readings: Reading = mysql.table("app.readings")\n'
    "table ranked:\n    from readings\n    select:\n        id\n        k\n"
    "        place = row_number() window(partition by k order by id)\n"
    "        other = {rank}() window(partition by k order by x)\n"
    "        running = count() window(partition by k order by id)\n"
    "table result:\n{body}"
)


@pytest.mark.parametrize(
    ("rank", "body", "written"),
    [
        pytest.param(
            "rank",
            "    from ranked\n    where place == 1\n    select id\n",
            "\nFROM `ranked`\nWHERE `place` <= 1",
            id="field first",
        ),
        pytest.param(
            "dense_rank",
            "    from ranked\n    where 1 == other and k is not None\n    select id\n",
            "\nWHERE (1 >= `other`) AND (`k` IS NOT NULL)",
            id="literal first",
        ),
        pytest.param(
            "rank",
            "    from ranked\n    where other == 2 or running == 1 or place != 1\n"
            "    select id\n",
            "\nWHERE ((`other` = 2) OR (`running` = 1)) OR (`place` <> 1)",
            id="no first rank",
        ),
        pytest.param(
            "rank",
            "    from ranked\n    left join readings on readings.id == ranked.id\n"
            "    where ranked.place == 1\n    select id = ranked.id, x = readings.x\n",
            "\nWHERE `ranked`.`place` = 1",
            id="in a join",
        ),
    ],
)
def test_mysql_tests_a_first_rank_as_a_bound(
    tmp_path: Path, rank: str, body: str, written: str
) -> None:
    """No rank is below 1, and for `= 1` MySQL indexes the stored relation first. A JOIN
    keeps `=`, which lets MySQL join the relation by an index that ends in the rank."""
    source = PLACED.format(rank=rank, body=body)
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    assert sql.split(")\nSELECT", 1)[1].split(";")[0].rstrip("\n").endswith(written), (
        sql
    )


FIRST_ROWS = "table firsts:\n    from ranked\n    where place == 1\n    select id, k\n"
SIZES = "table sizes:\n    from firsts\n    group by id\n    select id, n = count()\n"
FULL_ROWS = (
    "table firsts:\n    from readings\n    full join ranked on ranked.id == readings.id\n"
    "    where ranked.place == 1\n    select id = readings.id, k = ranked.k\n"
)
FULL_RANKS = (
    FULL_ROWS.replace("firsts", "held")
    .replace("    where ranked.place == 1\n", "")
    .replace("k = ranked.k", "k = ranked.k, place = ranked.place")
)
FIRST_ROW = "    qualify row_number() window(partition by k order by id) == 1\n"
JOINING = (
    "    from readings\n    inner join {0} on {0}.id == readings.id\n"
    "    select id = readings.id, {1}\n"
)


@pytest.mark.parametrize(
    ("before", "body", "alone", "joined"),
    [
        pytest.param(
            FIRST_ROWS, JOINING.format("firsts", "k = firsts.k"), 0, 1, id="filter"
        ),
        # Each statement writes the relation for its own readers.
        pytest.param(
            FIRST_ROWS + SIZES,
            JOINING.format("firsts", "k = firsts.k"),
            0,
            1,
            id="filter after groups",
        ),
        # MySQL stores the groups, and reads the ranks for them in no JOIN.
        pytest.param(
            FIRST_ROWS
            + "table pairs:\n"
            + JOINING.format("firsts", "k = firsts.k")
            + SIZES,
            JOINING.format("sizes", "n = sizes.n"),
            1,
            0,
            id="groups after a filter",
        ),
        # MySQL stores the rows that a QUALIFY tests for that test, also under a JOIN.
        pytest.param(
            "table latest:\n    from readings\n    select id, k\n" + FIRST_ROW,
            JOINING.format("latest", "k = latest.k"),
            1,
            0,
            id="qualify",
        ),
        pytest.param(
            "",
            "    from readings\n    inner join ranked on ranked.id == readings.id\n"
            "    where ranked.place == 1\n    select id = readings.id, k = ranked.k\n"
            + FIRST_ROW.replace("by k order by id", "by ranked.k order by readings.id"),
            1,
            1,
            id="qualify over a join",
        ),
        # MySQL merges the SELECT of a QUALIFY without a window, and the JOIN with it.
        pytest.param(
            "",
            JOINING.format("ranked", "k = ranked.k")
            + "    qualify ranked.place == 1\n",
            0,
            1,
            id="qualify of a joined rank",
        ),
        pytest.param(
            "",
            JOINING.format("ranked", "place = ranked.place")
            + "    qualify place == 1\n",
            0,
            1,
            id="qualify of a joined output",
        ),
        # MySQL stores the rows of a FULL JOIN, a UNION ALL, apart from the test.
        pytest.param(
            "",
            JOINING.format("ranked", "k = ranked.k").replace("inner", "full")
            + "    qualify ranked.place == 1\n",
            1,
            0,
            id="qualify over a full join",
        ),
        pytest.param(
            "",
            JOINING.format("ranked", "k = ranked.k")
            .replace("inner", "full")
            .replace("    select", "    where ranked.place == 1\n    select"),
            1,
            0,
            id="filter over a full join",
        ),
        pytest.param(
            FIRST_ROWS,
            JOINING.format("firsts", "k = firsts.k").replace("inner", "full"),
            0,
            1,
            id="filter in a full join",
        ),
        pytest.param(
            "table kept:\n    from readings\n    select id\n",
            JOINING.format("ranked", "k = ranked.k")
            .replace("ranked.id ==", "ranked.place == 1 and ranked.id ==")
            .replace("inner", "left")
            .replace(
                "    select",
                "    full join kept on kept.id == readings.id\n    select",
            ),
            0,
            2,
            id="condition before a full join",
        ),
        # MySQL joins the stored rows of a FULL JOIN by an index too, also past a relation that
        # it merges.
        pytest.param(
            FULL_ROWS,
            JOINING.format("firsts", "k = firsts.k"),
            0,
            1,
            id="full join joined",
        ),
        pytest.param(
            FULL_ROWS
            + "table named:\n    from firsts\n    where id > 0\n    select id, k\n",
            JOINING.format("named", "k = named.k"),
            0,
            1,
            id="full join joined later",
        ),
        pytest.param(
            FULL_ROWS + SIZES,
            JOINING.format("sizes", "n = sizes.n"),
            1,
            0,
            id="groups after a full join",
        ),
        pytest.param(
            "",
            JOINING.format("ranked", "k = ranked.k")
            .replace("inner", "full")
            .replace(
                "    select",
                "    where any(r.k == ranked.k for r in readings)\n    select",
            )
            + "    qualify ranked.place == 1\n",
            0,
            1,
            id="qualify beside an any",
        ),
        pytest.param(
            FULL_RANKS,
            "    from held\n    where place == 1\n    select k\n",
            1,
            0,
            id="filter of a full join",
        ),
        pytest.param(
            FULL_RANKS,
            "    from held\n    select k\n    qualify held.place == 1\n",
            1,
            0,
            id="qualify of a full join",
        ),
        pytest.param(
            FULL_RANKS,
            JOINING.format("held", "k = held.k") + "    qualify held.place == 1\n",
            0,
            1,
            id="qualify of a joined full join",
        ),
        pytest.param(
            "",
            "    from ranked\n    select id, k\n    qualify ranked.place == 1\n",
            1,
            0,
            id="qualify of a rank",
        ),
    ],
)
def test_mysql_keeps_the_index_of_a_first_rank_for_a_join_alone(
    tmp_path: Path, before: str, body: str, alone: int, joined: int
) -> None:
    source = PLACED.format(rank="rank", body=body)
    source = source.replace("table result:\n", before + "table result:\n")
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    assert (sql.count(" <= 1"), sql.count("` = 1")) == (alone, joined), sql
    if before == FIRST_ROWS:
        assert "WHERE `place` <= 1" in run.json["artifacts"][-2]["sql"]


# A total over 38 digits fails in the call that reads it, so MySQL computes it once.
CHECKED_TOTAL = (
    "JSON_VALUE(CAST({} AS JSON), _utf8mb4'$' RETURNING DECIMAL(38, 4) ERROR ON ERROR)"
)


def test_mysql_tests_a_decimal_total_where_it_reads_it_once(tmp_path: Path) -> None:
    source = (
        "type Money = Decimal(20, 4)\n"
        "shape Payment:\n    id: Int\n    k: Text\n    paid: Money\n"
        'source payments: Payment = mysql.table("app.payments")\n'
        "table totals:\n    from payments\n    group by k\n"
        "    select k, total = sum(paid), share = sum(paid) / count()\n"
        "    having total > 1\n    order by total desc\n"
        "table running:\n    from payments\n    select:\n        id\n"
        "        total = sum(paid) window(partition by k order by id)\n"
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    totals, running = (item["sql"] for item in run.json["artifacts"])
    checked = CHECKED_TOTAL.format("SUM(`paid`)")
    assert f"    {checked} AS `total`,\n" in totals
    assert f"HAVING\n    {checked} > 1\n" in totals
    # A CAST inside the conversion would give the largest quotient for a larger one.
    assert re.search(
        r"\n    JSON_VALUE\(CAST\(CASE WHEN .* ELSE ROUND\(.*, 12\) END AS JSON\),"
        r" _utf8mb4'\$' RETURNING DECIMAL\(38, 12\) ERROR ON ERROR\) AS `share`\n",
        totals,
    )
    assert totals.count("SUM(") == totals.count(checked)
    over = (
        "SUM(`paid`) OVER (PARTITION BY `k` COLLATE utf8mb4_0900_bin ORDER BY `id` ASC)"
    )
    assert f"    {CHECKED_TOTAL.format(over)} AS `total`\n" in running
    assert running.count("SUM(") == 1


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
            + f"    order by i, jb, rb, n\n    limit 9\n{READ_IT}",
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
            None,
            id="beside the joins that an asof JOIN reads",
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


# A LEFT JOIN on two columns of the row before it, whose rows a later JOIN NULL-extends.
TWICE = """    from t
    let r = u
    left join r on r.b == t.a and r.b == t.k
"""
KEPT_TWICE = (
    f"table g:\n{TWICE}{{}}    select:\n        i = t.id\n        a = t.a\n"
    "        k = t.k\n        r = r.a\nquery q:\n    from v\n    let z = {}\n"
    "    {}\n    select:\n        i = v.id\n        a = z.a\n"
)
NEXT = "    let w = v\n    {}\n    select:\n        i = t.id\n        j = r.id\n        n = w.id\n"


@pytest.mark.parametrize(
    ("source", "held"),
    [
        *(
            pytest.param(
                f"query q:\n{TWICE.replace('r.b == t.a and r.b == t.k', on)}{NEXT.format(later)}",
                held,
                id=f"{on}; {later}",
            )
            for on, later, held in (
                (
                    "r.b == t.a and r.b == t.k",
                    "right join w on w.a == t.k",
                    "{w.a} = `t`.`k`",
                ),
                (
                    "r.b == t.a and r.b == t.k",
                    "right join w on t.a == w.a",
                    "`t`.`a` = {w.a}",
                ),
                (
                    "r.b == t.a and t.k == r.b",
                    "full join w on t.k == w.a",
                    "`t`.`k` = {w.a}",
                ),
                (
                    "r.b == t.a and not r.b != t.k",
                    "right join w on w.a in (t.k)",
                    "{w.a} IN (`t`.`k`)",
                ),
                (
                    "r.b == t.a and (r.b == t.k or 1 == 2)",
                    "right join w on w.a == t.k",
                    "{w.a} = `t`.`k`",
                ),
                (
                    "r.b == t.a and (r.a == 1 or r.b == t.k)",
                    "right join w on w.a == t.a",
                    "{w.a} = `t`.`a`",
                ),
                (
                    "r.b == t.a + 0 and (r.k <= t.k or r.k == t.k)",
                    "right join w on w.a == t.k",
                    "{w.a} = `t`.`k`",
                ),
                ("r.b == t.a and r.b == t.k", "right join w on w.a == t.b", None),
                ("r.b == t.a and r.b == t.k", "right join w on w.a >= t.k", None),
                (
                    "r.b == t.a and r.b == t.k",
                    "right join w on w.a == t.k and w.b == r.k",
                    None,
                ),
                ("r.b == t.a and r.b == t.k", "left join w on w.a == t.k", None),
                ("r.b == t.a and r.a == t.k", "right join w on w.a == t.k", None),
                ("r.b == t.a and r.b <= t.k", "right join w on w.a == t.a", None),
                (
                    "r.b == 1 and (r.b == t.k or r.a == t.k)",
                    "right join w on w.a == t.k",
                    None,
                ),
            )
        ),
        *(
            pytest.param(
                KEPT_TWICE.format(where, name, later) + more,
                held,
                id=f"{where.strip()} {later} {more[-20:]!r}",
            )
            for where, name, later, more, held in (
                (
                    "",
                    "g",
                    "left join z on z.k == v.a",
                    "",
                    "`z`.`k` = {v.a}",
                ),
                (
                    "    where t.b == t.k\n",
                    "g",
                    "full join z on z.a == v.a",
                    "",
                    "`z`.`a` = {v.a}",
                ),
                (
                    "",
                    "h",
                    "left join z on v.a == z.a",
                    "table h:\n    from g\n    where g.a == g.k\n    select:\n"
                    "        a = k\n        c = a\n",
                    "{v.a} = `z`.`a`",
                ),
                (
                    "",
                    "h",
                    "left join z on z.a == v.a",
                    "table h:\n    from t\n    let j = u\n    let r = u\n"
                    "    full join j on t.b == j.b\n"
                    "    left join r on r.b == t.a and r.b == j.k\n"
                    "    select:\n        i = t.id\n        a = t.a\n",
                    "`z`.`a` = {v.a}",
                ),
                ("", "g", "left join z on z.k == v.a and z.r == v.b", "", None),
                ("", "g", "inner join z on z.k == v.a", "", None),
                (
                    "",
                    "h",
                    "left join z on z.a == v.a",
                    "table h:\n    from g\n    group by k, r\n    select:\n        a = k\n        n = count()\n",
                    None,
                ),
            )
        ),
    ],
)
def test_mysql_keeps_each_equality_of_an_outer_join_inside_another(
    tmp_path: Path, source: str, held: str | None
) -> None:
    """MySQL 8.4.12 takes `r.b`, `t.a` and `t.k` for one column with that of `v`, and its hash join
    of the inner two tests `r.b = t.a` twice: `COALESCE(w.a, w.a) = t.k` is no such equality."""
    run = cli_public.emit_sql(tmp_path, PUSHED + source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    sql = next(item["sql"] for item in run.json["artifacts"] if item["name"] == "q")
    # The two SELECTs of a FULL JOIN have its ON.
    count = (2 if "full join w" in source or "full join z" in source else 1) * (
        held is not None
    )
    assert sql.count("COALESCE(") == count, sql
    position = int(not (held or "").startswith("{"))
    assert misread_equalities(sql) == [(position, position)] * count
    plain = re.sub(r"COALESCE\((`[^)]*`), \1\)", r"\1", sql)
    assert misread_equalities(plain) == [(position, None)] * count
    if held:
        text = re.sub(r"\{(\w)\.(\w)\}", r"COALESCE(`\1`.`\2`, `\1`.`\2`)", held)
        assert sql.count(text) == count, sql


AROUND = f"""table g:
{TWICE}    let w = v
    right join w on {{}}
{{}}    select:
        a = t.a
        k = w.k
        i = w.id
table h:
    from g
    where g.k == g.a
    select:
        i = g.i
query q:
{{}}    select:
        i = v.id
"""
JOINS_G = "    from v\n    let z = g\n    inner join z on {}\n"


@pytest.mark.parametrize(
    ("on", "where", "body", "held"),
    [
        ("w.k == t.a", "", JOINS_G.format("z.i == v.id"), ["{w} = `t`.`a`"]),
        ("w.k == t.a", "    where w.k == t.a\n", JOINS_G.format("z.i == v.id"), []),
        ("w.k == t.a", "", JOINS_G.format("z.i == v.id and z.k == z.a"), []),
        ("w.k == t.a", "", JOINS_G.replace("= g", "= h").format("z.i == v.id"), []),
        # The relation ends in a LIMIT, past which MySQL sees no later equality.
        (
            "w.k == t.a",
            "",
            "    from v\n    where any(z.i == v.id and z.k == z.a for z in g)\n",
            ["{w} = `t`.`a`"],
        ),
        (
            "w.k == t.a and t.b == w.k",
            "",
            JOINS_G.format("z.i == v.id"),
            ["{w} = `t`.`a`", "`t`.`b` = {w}"],
        ),
        (
            "w.k == t.a",
            "",
            JOINS_G.format("z.i == v.id")
            + "    let y = h\n    inner join y on y.i == v.k\n",
            ["{w} = `t`.`a`", "{g} = `g`.`a`"],
        ),
    ],
)
def test_mysql_coalesces_all_equalities_with_a_column_from_outside_or_none(
    tmp_path: Path, on: str, where: str, body: str, held: list[str]
) -> None:
    """MySQL makes `w.k` of a COALESCE the column of `t` that another equality sets it equal to,
    and in the relation of a test it then looks `t` up by a column of its own and loses rows."""
    source = PUSHED + AROUND.format(on, where, body)
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    sql = next(item["sql"] for item in run.json["artifacts"] if item["name"] == "q")
    assert sql.count("COALESCE(") == len(held), sql
    column = r"COALESCE\((`w`\.`k`), \1\)"
    other = r"COALESCE\((`g`\.`k`), \1\)"
    for text in held:
        text = re.escape(text).replace(r"\{w\}", column).replace(r"\{g\}", other)
        assert re.search(text, sql), sql
    assert [need for need, _ in misread_equalities(sql) if need is not None] == [
        have for _, have in misread_equalities(sql) if have is not None
    ]


BESIDE = """table n:
    from u
    let e = v
    left join e on e.id == u.a
    select:
        b = u.b
        i = u.k
query q:
    from t
    let c = v
    let r = {}
    let d = v
{}    select:
        i = t.id
"""
LINKED = "    inner join c on c.k == t.a\n"
JOINED_TWICE = "    left join r on r.b == t.a and r.b == t.k\n"
FURTHER = "    left join d on d.k == t.a and d.k == r.{}\n"


@pytest.mark.parametrize(
    ("name", "joins", "held"),
    [
        ("u", LINKED + JOINED_TWICE + FURTHER.format("a"), "`d`.`k` = {r.a}"),
        ("u", LINKED + JOINED_TWICE + FURTHER.format("b"), None),
        (
            "u",
            LINKED + JOINED_TWICE + "    left join d on d.b == t.b and c.k == r.a\n",
            "`c`.`k` = {r.a}",
        ),
        (
            "u",
            LINKED + JOINED_TWICE + FURTHER.format("a") + "    where r.a is not None\n",
            None,
        ),
        (
            "u",
            LINKED
            + "    left join r on t.a == t.k and (r.a == t.k or r.b <= t.k)\n"
            + "    left join d on d.id == t.id\n",
            "{r.a} = `t`.`k`",
        ),
        (
            "n",
            LINKED + "    left join r on r.b == t.a\n" + FURTHER.format("i"),
            "`d`.`k` = {r.i}",
        ),
        ("n", "    left join r on r.b == t.a\n" + FURTHER.format("i"), None),
        ("u", LINKED + "    left join r on r.b == t.a\n" + FURTHER.format("a"), None),
    ],
)
def test_mysql_tests_no_column_of_a_joined_table_that_another_on_makes_equal(
    tmp_path: Path, name: str, joins: str, held: str | None
) -> None:
    """A hash join of MySQL needs a column of `r` for `t.a = t.k`, and takes the first one that any
    ON makes equal to them: `r.a` by the ON of `d`, not `r.b`."""
    source = PUSHED + BESIDE.format(name, joins)
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    sql = next(item["sql"] for item in run.json["artifacts"] if item["name"] == "q")
    assert sql.count("COALESCE(") == (held is not None), sql
    assert all(need == have for need, have in misread_equalities(sql)), sql
    if held:
        text = re.sub(r"\{(\w)\.(\w)\}", r"COALESCE(`\1`.`\2`, `\1`.`\2`)", held)
        assert text in sql, sql


def test_mysql_keeps_that_test_among_the_rows_that_an_asof_join_reads(
    tmp_path: Path,
) -> None:
    """The WHERE stands with those rows in the window and with their latest times."""
    shapes = PUSHED + TIMED.partition("query q:")[0]
    source = (
        "table g:\n    from s\n    let j = v\n    inner join j on s.kind == j.k\n"
        "    let r = u\n    left join r on s.kind == r.b\n"
        "    group by s.id, j.b, r.b, s.day\n    select:\n        i = s.id\n"
        "        jb = j.b\n        rb = r.b\n        day = s.day\n        n = count()\n"
        "query q:\n    from g\n    asof left join p on p.kind == g.i and p.day <= g.day\n"
        "    where jb == rb\n    select:\n        i = g.i\n        found = p.day\n"
    )
    run = cli_public.emit_sql(tmp_path, shapes + source, "mysql", "--format", "json")

    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    assert sql.count("\nWHERE `g`.`jb` = COALESCE(`g`.`rb`, `g`.`rb`)\n") == 2, sql
    assert sql.count("COALESCE(") == 2


SALES = (
    "shape Sale:\n"
    "    region: Text | None\n"
    "    qty: Int\n"
    "    rate: Float | None\n"
    "    amount: Decimal(12, 2)\n"
    "    fee: Decimal(12, 2) | None\n"
    "    big: Decimal(60, 25)\n"
    "    bare: Decimal\n"
    'source sales: Sale = mysql.table("sales")\n'
)


def _sales(tmp_path: Path, body: str) -> cli_public.Run:
    return cli_public.emit_sql(tmp_path, SALES + body, "mysql", "--format", "json")


def test_a_mysql_file_reads_a_decimal_quantile_from_ranked_rows(tmp_path: Path) -> None:
    """MySQL has no ordered-set aggregate: the rows get a rank first, one for each argument, and
    the value is the weighted sum of the two rows around the position, in DECIMAL throughout."""
    run = _sales(
        tmp_path,
        "query q:\n    from sales\n    where qty > 1\n    group by region\n    select:\n"
        "        region\n        m = median(amount)\n        h = quantile(amount, 0.9)\n"
        "        f = quantile(fee, 1.0)\n        n = count(fee)\n    having m > 1.5\n",
    )
    assert run.code == 0, run.json
    sql = run.json["artifacts"][0]["sql"]
    value = "`__pietto_ranked`.`__pietto_ranked_{}`"

    def away(at: int, fraction: str) -> str:
        rank, count = value.format(f"rank_{at}"), value.format(f"count_{at}")
        return f"ABS({rank} - 1 - {fraction} * ({count} - 1))"

    def exact(fraction: str) -> str:
        away_ = away(0, fraction)
        return f"SUM(CASE WHEN {away_} < 1 THEN {value.format(1)} * (1 - {away_}) END)"

    lines = sql.splitlines()
    assert lines[2:4] == [
        f"    CAST({exact('0.5')} AS DECIMAL(13, 3)) AS `m`,",
        f"    CAST({exact('0.9')} AS DECIMAL(13, 3)) AS `h`,",
    ]
    # A whole position reads one row: no product, and the scale of the argument.
    top = away(1, "CAST(1 AS DECIMAL(1, 0))")
    assert (
        lines[4] == f"    SUM(CASE WHEN {top} < 1 THEN {value.format(2)} END) AS `f`,"
    )
    region = "PARTITION BY `region` COLLATE utf8mb4_0900_bin"
    # Each argument has one window, where the rows of None have ranks and a count of their own.
    full = "ROWS BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING"
    ranks = ",\n".join(
        f"    ROW_NUMBER() OVER `__pietto_ranked_window_{at}` AS `__pietto_ranked_rank_{at}`,\n"
        f"    COUNT(*) OVER (`__pietto_ranked_window_{at}` {full})"
        f" AS `__pietto_ranked_count_{at}`"
        for at in range(2)
    )
    assert sql.partition("FROM (\n")[2].partition(") AS `__pietto_ranked`")[0] == (
        "SELECT\n    `region` AS `__pietto_ranked_0`,\n"
        "    `amount` AS `__pietto_ranked_1`,\n    `fee` AS `__pietto_ranked_2`,\n"
        f"{ranks}\nFROM `sales`\nWHERE `qty` > 1\nWINDOW\n"
        f"    `__pietto_ranked_window_0` AS ({region} ORDER BY `amount`),\n"
        f"    `__pietto_ranked_window_1` AS ({region}, `fee` IS NULL ORDER BY `fee`)\n"
    )
    # The sum itself has the exact value.
    assert lines[-2:] == ["HAVING", f"    {exact('0.5')} > 1.5"]


@pytest.mark.parametrize(
    ("call", "image"),
    (
        ("quantile(rate, 0.9)", "THEN `__pietto_ranked`.`__pietto_ranked_0` END)"),
        (
            "median(qty)",
            "THEN CAST(`__pietto_ranked`.`__pietto_ranked_0` AS DOUBLE) END)",
        ),
        (
            "median(Float(amount))",
            "THEN (CAST(`__pietto_ranked`.`__pietto_ranked_0` AS DOUBLE)) END)",
        ),
    ),
)
def test_a_mysql_file_reads_a_float_quantile_as_a_double(
    tmp_path: Path, call: str, image: str
) -> None:
    run = _sales(tmp_path, f"query q:\n    from sales\n    select x = {call}\n")
    assert run.code == 0, run.json
    sql = run.json["artifacts"][0]["sql"]
    assert image in sql and "SUM(" not in sql
    # The difference of two Float values can pass DOUBLE; that of two Int values cannot.
    assert ("GREATEST(" in sql) is ("qty" not in call)
    # A row of None can be the first of its own ranks, whose count is not that of the values.
    known = "_rank_0` = 1 AND `__pietto_ranked`.`__pietto_ranked_0` IS NOT NULL THEN"
    assert (known in sql) is ("rate" in call)


def test_a_mysql_file_reads_the_quantiles_of_a_relation_and_of_a_join(
    tmp_path: Path,
) -> None:
    run = _sales(
        tmp_path,
        "table regions:\n    from sales\n    group by region\n    select:\n        region\n"
        "        m = median(amount)\n        r = rank() window(order by region)\n"
        "    qualify r < 4\n"
        "query joined:\n    from sales\n"
        "    inner join regions on regions.region == sales.region\n"
        "    group by sales.region\n"
        "    select:\n        region = sales.region\n        m = median(sales.fee)\n"
        "    order by m desc, region\n    limit 3\n"
        "query rounded:\n    from sales\n"
        "    select m = round(median(amount), 2), f = Float(median(amount)) / count()\n",
    )
    assert run.code == 0, run.json
    sql = {item["name"]: item["sql"] for item in run.json["artifacts"]}
    ranked = ") AS `__pietto_ranked`"
    assert sql["regions"].index(ranked) < sql["regions"].index("`__pietto_qualify`")
    join = sql["joined"].rindex("JOIN")
    assert sql["joined"].rindex("ROW_NUMBER()") < join < sql["joined"].rindex(ranked)
    assert sql["joined"].endswith("LIMIT 3")
    # `round` reads the exact value: the sum is rounded once.
    assert "CAST(ROUND(SUM(CASE WHEN ABS(" in sql["rounded"]
    assert sql["rounded"].count("ROW_NUMBER()") == 1


@pytest.mark.parametrize(
    "call",
    [
        "sum(m) window(order by region)",
        "avg(h) window()",
        "max(m) window(order by region)",
        "min(m * 2) window(order by region)",
        "sum(f) window(order by region)",
        "avg(i) window(order by region)",
        "count(h) window(order by region)",
        "rank() window(order by h)",
    ],
)
def test_a_mysql_file_computes_a_window_over_a_selected_quantile(
    tmp_path: Path, call: str
) -> None:
    run = _sales(
        tmp_path,
        "query q:\n    from sales\n    group by region\n    select:\n        region\n"
        "        m = median(amount)\n        h = quantile(amount, 0.9)\n"
        f"        f = median(Float(amount))\n        i = median(qty)\n        w = {call}\n",
    )
    assert run.code == 0, run.json
    [artifact] = run.json["artifacts"]
    assert artifact["sql"].count("ROW_NUMBER() OVER ") == 3


@pytest.mark.parametrize(
    ("call", "code", "at", "text"),
    (
        ("quantile(big, 0.123456)", "PIE-S2104", "0.123456", "at most 30"),
        ("median(bare)", "PIE-B1000", None, "median of a bare Decimal"),
    ),
)
def test_a_mysql_file_refuses_a_quantile_that_a_decimal_cannot_hold(
    tmp_path: Path, call: str, code: str, at: str | None, text: str
) -> None:
    line = f"    select x = {call}"
    run = _sales(tmp_path, f"query q:\n    from sales\n{line}\n")
    assert (run.code, run.codes, run.json["artifacts"]) == (1, [code], [])
    [diagnostic] = run.json["diagnostics"]
    assert text in diagnostic["message"]
    if at is not None:
        assert diagnostic["location"]["column"] == line.index(at) + 1
        assert diagnostic["message"].endswith(
            "write fewer digits in q, convert the argument with Float(...), or select "
            "round(x, n) with fewer decimal places in an earlier query"
        )
        (tmp_path / "ways").mkdir()
        ways = _sales(
            tmp_path / "ways",
            "query fewer:\n    from sales\n    select x = quantile(big, 0.12)\n"
            "query float:\n    from sales\n    select x = quantile(Float(big), 0.123456)\n"
            "table earlier:\n    from sales\n    select r = round(big, 2)\n"
            "query rounded:\n    from earlier\n    select x = quantile(r, 0.123456)\n",
        )
        assert ways.code == 0, ways.json


def test_a_refused_relation_leaves_the_next_statement_as_it_is_alone(
    tmp_path: Path,
) -> None:
    """`broken` stands on the side of a LEFT JOIN that can be NULL, where an existence test is
    compared with 1. Its refusal left that for the query after it."""
    head = (
        "shape Item:\n    id: Int\n    rate: Float\n    item_key = unique(id)\n\n"
        'source items: Item = mysql.table("items")\nsource others: Item = mysql.table("others")\n\n'
    )
    refused = (
        "table broken:\n    from items\n    where any(o.id == items.id for o in others)\n"
        "    select id, rest = rate % 2.0\n\n"
        "query first:\n    from items\n    let b = broken\n    left join b on b.id == items.id\n"
        "    select id = items.id, rest = b.rest\n\n"
    )
    query = (
        "query plain:\n    from items\n"
        "    where any(o.id == items.id for o in others)\n    select id\n"
    )
    found = []
    for name, text in (("alone", head + query), ("after", head + refused + query)):
        (tmp_path / name).mkdir()
        run = cli_public.emit_sql(tmp_path / name, text, "mysql", "--format", "json")
        [plain] = [a["sql"] for a in run.json["artifacts"] if a["name"] == "plain"]
        found.append(re.sub(r"_pietto_value_\d", "_pietto_value", plain))
    assert found[0] == found[1]
    assert found[0].endswith("= `items`.`id`)")


@pytest.mark.parametrize(
    "before,body,written",
    [
        pytest.param(
            "",
            "    from users\n    select:\n        email = age\n        age = email\n    order by users.age\n",
            "FROM `app`.`users` AS `__pietto_input1`\nORDER BY\n    `__pietto_input1`.`age` ASC",
            id="a source, which may be a view with a table of its name",
        ),
        pytest.param(
            "",
            "    from users\n    let u = users\n    inner join u on users.email == u.email\n"
            "    select:\n        users.email\n        other = u.age + 1\n"
            "        n = count() window(partition by u.age order by users.age, users.email)\n"
            "    order by users.age + 1\n",
            "ORDER BY\n    `__pietto_input1`.`age` + 1 ASC",
            id="a computed key beside the same sum of another table",
        ),
        pytest.param(
            "",
            "    from users\n    select:\n        age = email\n    order by +users.age\n",
            "FROM `app`.`users` AS `__pietto_input1`\nORDER BY\n    +`__pietto_input1`.`age` ASC",
            id="a key with a unary plus",
        ),
        pytest.param(
            "",
            "    from users\n    select:\n        email = +age\n    order by users.email\n",
            "FROM `app`.`users` AS `__pietto_input1`\nORDER BY\n    `__pietto_input1`.`email` IS NULL,",
            id="an output with a unary plus",
        ),
        pytest.param(
            "table named:\n    from users\n    select:\n        email\n        years = +age\n",
            "    from named\n    select:\n        email = years\n    order by named.email\n",
            "FROM `named` AS `__pietto_input1`\nORDER BY\n    `__pietto_input1`.`email` IS NULL,",
            id="an output with a unary plus in a relation below",
        ),
        pytest.param(
            "table flags:\n    from users\n    select:\n        age\n        none = email is None\n"
            '        mail = nullif(email, "x")\n',
            "    from flags\n    select:\n        age\n        none\n    order by mail\n",
            "FROM `flags` AS `__pietto_input1`\nORDER BY\n    `__pietto_input1`.`mail` IS NULL,"
            " `__pietto_input1`.`mail` COLLATE utf8mb4_0900_bin ASC",
            id="what places None beside another test for None",
        ),
        pytest.param(
            "table named:\n    from users\n    select email, age\n"
            "table minors:\n    from named\n    select email, age, minor = age < 18\n",
            "    from users\n    inner join minors on minors.email == users.email\n"
            "    select users.email, age = minors.age, minor = minors.minor\n"
            "    order by not (users.age >= 18)\n",
            "ORDER BY\n    NOT (`__pietto_input1`.`age` >= 18) ASC",
            id="a key with a NOT, which stands in the comparison to MySQL",
        ),
        pytest.param(
            "table hidden:\n    from users\n    select:\n        __pietto_order_0 = age\n        email\n",
            "    from hidden\n    select:\n        email\n"
            "        n = count() window(order by __pietto_order_0)\n        m = nullif(email, email)\n"
            "    order by m, email\n",
            "OVER (ORDER BY `__pietto_order_0` ASC)",
            id="a column with the name that a hidden key would have",
        ),
    ],
)
def test_mysql_takes_no_output_for_a_key(
    tmp_path: Path, before: str, body: str, written: str
) -> None:
    """MySQL knows an output that it reads through a merged relation by its name, or by its SQL
    there, and by the alias of the table below, and takes it for a key that is written alike."""
    source = SOURCE + before + "query result:\n" + body
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")
    assert run.code == 0, run.json
    assert written in without_alias_digest(run.json["artifacts"][-1]["sql"])


@pytest.mark.parametrize("table", ["app.sales", "daily"])
def test_a_view_of_emitted_sql_has_no_alias_of_its_reader(
    tmp_path: Path, table: str
) -> None:
    """A view that is made of the SQL of the first query has its alias inside it. Were that the
    alias of a reader too, MySQL would sort the reader's window by the output `amount`. The table
    can have the view's name, in another database."""
    shape = (
        "shape Row:\n    id: Int\n    amount: Int\n    net: Int\n    key = unique(id)\n"
        'source rows: Row = mysql.table("{}")\n'
    )
    first = "query report:\n    from rows\n    select id, amount = net, net = amount\n    order by rows.amount, id\n"
    reader = (
        "query result:\n    from rows\n    select:\n        id\n        amount = net\n"
        "        place = row_number() window(order by rows.amount, id)\n"
    )
    other = "query other:\n    from rows\n    select id\n"
    found = []
    for text, of in ((first, table), (reader, "daily"), (other + reader, "daily")):
        source = shape.format(of) + text
        run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")
        assert run.code == 0, run.json
        aliases = set(re.findall(r"__pietto_\w+", run.json["artifacts"][-1]["sql"]))
        assert len(aliases) == 1
        found.extend(aliases)
    assert found[0] != found[1] == found[2]


BEGUN = """shape Row:
    id: Int
    kind: Int
    day: Date
    begun: Timestamp
    ended: Timestamp
    note: Text
    paid: Bool
    sent: Bool
source rows: Row = mysql.table("app.rows")
early: Timestamp = "2020-01-01 00:00:00"
table other:
    from rows
    select:
        id
        v = {value}
query result:
    from rows
    {join} join other on other.id == rows.kind
    where not (other.v {test})
    select id = rows.id
"""


@pytest.mark.parametrize(
    "value,test,plain,written",
    [
        (
            "(begun if kind > 1 else ended)",
            '> "2021-01-01 00:00:00"',
            "    CASE WHEN (`kind` > 1) THEN `begun` ELSE `ended` END AS `v`",
            "    CASE WHEN TRUE THEN (CASE WHEN (`kind` > 1) THEN `begun` ELSE `ended` END) ELSE NULL END AS `v`",
        ),
        (
            "coalesce(begun, ended)",
            '> "2021-01-01 00:00:00"',
            "    COALESCE(`begun`, `ended`) AS `v`",
            "    CASE WHEN TRUE THEN COALESCE(`begun`, `ended`) ELSE NULL END AS `v`",
        ),
        (
            "note is None",
            "== True",
            "    `note` IS NULL AS `v`",
            "    (LENGTH(`note`) <=> NULL) AS `v`",
        ),
        (
            "not (note is not None and paid)",
            "== True",
            "    NOT ((`note` IS NOT NULL) AND `paid`) AS `v`",
            "    NOT ((NOT (LENGTH(`note`) <=> NULL)) AND `paid`) AS `v`",
        ),
        (
            "(note is not None)",
            "== True",
            "    `note` IS NOT NULL AS `v`",
            "    `note` IS NOT NULL AS `v`",
        ),
        (
            "(1 if note is None else 2)",
            "> 1",
            "    CASE WHEN (`note` IS NULL) THEN 1 ELSE 2 END AS `v`",
            "    CASE WHEN (LENGTH(`note`) <=> NULL) THEN 1 ELSE 2 END AS `v`",
        ),
        # Such a value is there without the row.
        *(
            (
                value,
                '> "2021-01-01 00:00:00"',
                f"    {sql} AS `v`",
                f"    CASE WHEN (`id` = `id`) THEN {sql} ELSE NULL END AS `v`",
            )
            for value, sql in [
                (
                    "coalesce(nullif(begun, ended), early)",
                    "COALESCE(CAST(CAST(NULLIF(`begun`, `ended`) AS CHAR) AS DATETIME(6)), "
                    "TIMESTAMP '2020-01-01 00:00:00.000000')",
                ),
            ]
        ),
        # MySQL finds these tests TRUE without the row, so the value asks for the row.
        *(
            (
                f"(early if {test} else ended)",
                '> "2021-01-01 00:00:00"',
                f"    CASE WHEN {sql} THEN TIMESTAMP '2020-01-01 00:00:00.000000' ELSE `ended` END AS `v`",
                f"    CASE WHEN (`id` = `id`) THEN (CASE WHEN {sql} THEN "
                "TIMESTAMP '2020-01-01 00:00:00.000000' ELSE `ended` END) ELSE NULL END AS `v`",
            )
            for test, sql in [
                ("kind > 1", "(`kind` > 1)"),
                ("kind != 9", "(`kind` <> 9)"),
                ("paid and sent", "(`paid` AND `sent`)"),
                ("paid or sent", "(`paid` OR `sent`)"),
                ("begun <= ended", "(`begun` <= `ended`)"),
            ]
        ),
        *(
            (value, "> 1", f"    {sql} AS `v`", f"    {sql} AS `v`")
            for value, sql in [
                (
                    "(kind if kind > 1 else id)",
                    "CASE WHEN (`kind` > 1) THEN `kind` ELSE `id` END",
                ),
                ("year(day)", "CAST(YEAR(`day`) AS SIGNED)"),
            ]
        ),
    ],
)
def test_mysql_finds_a_computed_value_none_without_its_row(
    tmp_path: Path, value: str, test: str, plain: str, written: str
) -> None:
    """Over columns that are NOT NULL MySQL takes such a value for one that is never NULL, also
    for a row that an outer JOIN does not find. Where no outer JOIN reads it the SQL is plain."""
    for join, output in (("left", written), ("inner", plain)):
        source = BEGUN.format(value=value, test=test, join=join)
        run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")
        assert run.code == 0, run.json
        sql = run.json["artifacts"][-1]["sql"]
        assert output + "\nFROM" in sql
        assert EVERY_ROW not in sql


@pytest.mark.parametrize(
    ("below", "value", "written"),
    [
        ("", "b is None or {}", "(`b` <=> NULL)"),
        ("", "not (b is not None) or {}", "(NOT (NOT (`b` <=> NULL)))"),
        ("", "1 if b is None else (2 if {} else 3)", "(`b` <=> NULL)"),
        (
            "table below:\n    from rows\n    select id, no = b is None\n",
            "no or {}",
            None,
        ),
        # MySQL stores the table for each of these in any case.
        ("", "b is not None and {}", "(`b` IS NOT NULL)"),
        ("", "b is None or a > 5 or {}", "(`b` IS NULL)"),
        ("", "b is None or any(r.id == rows.id for r in rows)", "(`b` IS NULL)"),
    ],
)
def test_mysql_stores_a_table_with_an_any_beside_null_tests(
    tmp_path: Path, below: str, value: str, written: str | None
) -> None:
    """MySQL takes `b IS NULL` for a constant where the database declares b NOT NULL. It then merged the
    table, and `state` had a value for a row that the outer JOIN does not find."""
    value = value.format("any(r.id == 1 for r in rows)")
    sql = _read(
        tmp_path,
        f"{below}table states:\n    from {'below' if below else 'rows'}\n"
        f"    select id, state = {value}\n"
        "table q:\n    from rows\n    left join states on states.id == rows.a\n"
        "    where states.state is None\n    select rows.id\n",
    )
    assert (written or "    (`b` <=> NULL) AS `no`") in sql, sql
    assert EVERY_ROW not in sql


@pytest.mark.parametrize(
    ("value", "test"),
    [
        # MySQL refuses a comparison of a text of two collations (error 1267), also of a column of a view.
        ("k", "(LENGTH(`label`) <=> NULL)"),
        ("concat(k, Text(id))", "(LENGTH(`label`) <=> NULL)"),
        ('coalesce(nullif(k, "x"), Text(id))', "(LENGTH(`label`) <=> NULL)"),
        ("(k if p else Text(id))", "(LENGTH(`label`) <=> NULL)"),
        ("trim(k)", "(LENGTH(`label`) <=> NULL)"),
        ("a + 1", "(`label` <=> NULL)"),
        ("d", "(`label` <=> NULL)"),
    ],
)
@pytest.mark.parametrize("passed", [False, True])
def test_mysql_tests_a_text_that_can_join_two_collations_by_its_length(
    tmp_path: Path, value: str, test: str, passed: bool
) -> None:
    more = "table passed:\n    from named\n    select id, label\n" if passed else ""
    sql = _read(
        tmp_path,
        f"table named:\n    from rows\n    select id, label = {value}\n{more}"
        f"table states:\n    from {'passed' if passed else 'named'}\n"
        "    select id, gone = label is None or any(r.id == 1 for r in rows)\n"
        "table q:\n    from rows\n    left join states on states.id == rows.a\n"
        "    where states.gone is None\n    select rows.id\n",
    )
    assert test in sql, sql


@pytest.mark.parametrize(
    ("body", "test"),
    [
        # MySQL can merge the table into the side of an outer JOIN.
        (
            "    from rows\n    left join named on named.id == rows.a\n"
            "    where named.no is None\n    select rows.id\n",
            "    (LENGTH(CONCAT(`k`, (CAST(`id` AS CHAR)))) <=> NULL) AS `no`",
        ),
        # A GROUPING names the key of a rollup.
        (
            "    from named\n    let none = named.label is None\n    group by rollup(none)\n"
            "    select f = grouping(none), n = count()\n",
            "(LENGTH(`named`.`label`) <=> NULL)",
        ),
        (
            "    from both\n    let none = both.label is None\n    group by rollup(none)\n"
            "    select f = grouping(none), n = count()\n",
            "(LENGTH(`both`.`label`) <=> NULL)",
        ),
        (
            "    from rows\n    let none = k is None\n    group by rollup(none)\n"
            "    select f = grouping(none), n = count()\n",
            "(LENGTH(`k`) <=> NULL)",
        ),
        # MySQL can fail to compute the key of these groups.
        (
            "    from rows\n    left join keyed on keyed.n == rows.id\n"
            '    where keyed.label is None or keyed.label > "b"\n    select rows.id\n',
            "(LENGTH(`keyed`.`label`) <=> NULL)",
        ),
    ],
)
def test_mysql_compares_no_text_of_two_collations_with_none(
    tmp_path: Path, body: str, test: str
) -> None:
    tables = (
        "table named:\n    from rows\n    select id, label = concat(k, Text(id)), "
        "no = concat(k, Text(id)) is None\n"
        "table short:\n    from rows\n    select label = k\n"
        "table long:\n    from named\n    select label\n"
        "table both:\n    union all:\n        from short\n        from long\n"
        "table keyed:\n    from rows\n    let label = concat(k, Text(a * 1000))\n"
        "    group by label\n    select label, n = max(id)\n"
    )
    sql = _read(tmp_path, f"{tables}table q:\n{body}")
    assert test in sql, sql


@pytest.mark.parametrize(
    ("reader", "stored"),
    [
        (
            "    from states\n    where id > 1\n    select id, state\n    order by id, state\n    limit 5\n",
            False,
        ),
        ("    from states\n    select n = count(), top = max(a)\n", False),
        (
            "    from rows\n    where any(s.id == rows.a and s.state for s in states)\n    select id\n",
            False,
        ),
        (
            "    from rows\n    inner join states on states.id == rows.a\n    select rows.id\n",
            True,
        ),
        ("    from states\n    group by state\n    select state, n = count()\n", True),
        ("    from states\n    select n = count_distinct(state)\n", True),
        ("    from states\n    select id, next = a + 1\n", True),
    ],
)
def test_mysql_stores_a_table_with_an_any_only_where_a_row_can_change(
    tmp_path: Path, reader: str, stored: bool
) -> None:
    """Over a merged table MySQL can use an index, and reads the same rows for a query without a JOIN,
    groups, a `count_distinct` and a value that can fail."""
    sql = _read(
        tmp_path,
        "table states:\n    from rows\n"
        "    select id, a, state = b is None or any(r.id == 1 for r in rows)\n"
        f"table q:\n{reader}",
    )
    assert ("(`b` <=> NULL)" in sql, "(`b` IS NULL)" in sql) == (stored, not stored), (
        sql
    )


@pytest.mark.parametrize(
    "through", ["", "table more:\n    from states\n    select a, state\n"]
)
@pytest.mark.parametrize(
    ("condition", "coalesced"),
    [
        ('k == "x"', True),
        ("a > -0.4", True),
        ('k == "x" or b is None', True),
        ("a <= 4", False),
        ('k > "x"', False),
    ],
)
def test_mysql_reads_an_extreme_from_the_rows_of_a_table_that_it_may_merge(
    tmp_path: Path, through: str, condition: str, coalesced: bool
) -> None:
    """MySQL merges `states` where the database declares b NOT NULL. It then looked the MAX up by the
    condition of `states`, and gave the value of a row with another text."""
    sql = _read(
        tmp_path,
        f"table states:\n    from rows\n    where {condition}\n"
        "    select a, state = b is None or any(r.id == 1 for r in rows)\n"
        f"{through}table q:\n    from {'more' if through else 'states'}\n    select top = max(a)\n",
    )
    assert "(`b` IS NULL)" in sql
    assert ("MAX(COALESCE(`a`))" in sql) == coalesced, sql


@pytest.mark.parametrize("stored", ["", "    order by id\n    limit 9\n"])
def test_mysql_writes_a_text_that_an_outer_join_can_lack_without_a_collate(
    tmp_path: Path, stored: str
) -> None:
    """MySQL gives the row that a LEFT JOIN does not find NULL for a literal of a table that it merges,
    but the value itself for one with a COLLATE."""
    sql = _read(
        tmp_path,
        f'table labels:\n    from rows\n    select id, kind = "x"\n{stored}'
        "table tagged:\n    from labels\n"
        "    where any(r.k == labels.kind and r.a == labels.id for r in rows)\n"
        "    select id, kind\n"
        "table q:\n    from rows\n    left join tagged on tagged.id == rows.a\n"
        "    where tagged.kind is None\n    select rows.id\n",
    )
    collate = " COLLATE utf8mb4_0900_bin" if stored else ""
    assert f"    'x'{collate} AS `kind`\n" in sql, sql


@pytest.mark.parametrize("kind", ["inner", "left"])
@pytest.mark.parametrize(
    ("of", "cut"),
    [
        ("Timestamp", '"2024-03-10 07:00:00"'),
        ("Timestamp", "now()"),
        ("Instant", 'instant("2024-03-10 07:00:00", "UTC")'),
    ],
)
def test_mysql_asks_for_the_row_of_a_table_with_an_asof_join_by_what_its_select_reads(
    tmp_path: Path, of: str, cut: str, kind: str
) -> None:
    """The earlier table stands inside the derived table of the asof JOIN alone, so the test of
    the row names a column of that one (MySQL gave error 1054)."""
    constant = cut.startswith('"')
    source = (
        "shape Order:\n    id: Int\n    product: Int\n"
        f"    ordered_at: {of}\n    order_key = unique(id)\n\n"
        f"shape Price:\n    product: Int\n    valid_from: {of}\n"
        "    price_key = unique(product, valid_from)\n\n"
        'source orders: Order = mysql.table("orders")\n'
        'source prices: Price = mysql.table("prices")\n\n'
        "table priced:\n    from orders\n    let price = prices\n"
        f"    asof {kind} join price on orders.product == price.product"
        " and orders.ordered_at >= price.valid_from\n    select:\n"
        f"        shown = min(orders.ordered_at, {'CUT' if constant else cut})\n"
        "        id = orders.id\n\n"
        "query result:\n    from orders\n    left join priced on orders.ordered_at == priced.shown\n"
        "    select orders.id, found = priced.id\n"
    )
    if constant:
        source = f"CUT: {of} = {cut}\n\n{source}"
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")
    assert run.code == 0, run.json
    body = run.json["artifacts"][-1]["sql"].partition("`priced` AS (")[2]
    outputs = body.partition("\nFROM ")[0]
    ((left, right),) = re.findall(r"CASE WHEN \((\S+) = (\S+)\) THEN", outputs)
    assert left == right and left.startswith("`__pietto_asof`.")
    assert "`orders`." not in outputs


@pytest.mark.parametrize(
    ("value", "asks", "limited"),
    [
        ("add_months((begun if paid else early), 1)", 1, False),
        # NULL without the row, and a constant.
        ("add_months(begun, 1)", 0, False),
        ("add_months(early, 1)", 0, True),
    ],
)
def test_mysql_asks_once_for_the_row_of_a_time_that_a_condition_tests_for_none(
    tmp_path: Path, value: str, asks: int, limited: bool
) -> None:
    """A guard of the condition reads `v` within an IF, where MySQL computes it for a row that
    is not there, unless its own relation asks for the row or ends in a LIMIT."""
    source = BEGUN.format(value=value, test="is None", join="left")
    passed = "table passed:\n    from other\n    select id, v\nquery result"
    for old, new in (
        ("query result", passed),
        ("join other on other", "join passed on passed"),
        ("(other.v", "(passed.v"),
    ):
        source = source.replace(old, new)
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")
    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    assert sql.count("CASE WHEN (`id` = `id`) THEN ") == asks
    assert (EVERY_ROW in sql) is limited


@pytest.mark.parametrize(
    ("value", "asks"),
    [
        ("add_months(coalesce(nullif(begun, ended), early), 1)", True),
        ("add_months((early if paid and sent else begun), 1)", True),
        # NULL without the row.
        ("add_months(begun, 1)", False),
    ],
)
def test_mysql_asks_for_the_row_of_a_time_without_its_failures_too(
    tmp_path: Path, value: str, asks: bool
) -> None:
    """The guard of the second filter reads `__pietto_bare` for `v` where the filter is not true,
    so also in a row that is not there."""
    source = BEGUN.format(value=value, test='> "2021-01-01 00:00:00"', join="left")
    passed = "table passed:\n    from other\n    where id > 0\n    select id, v\nquery result"
    for old, new in (
        (
            "    from rows\n    select:",
            "    from rows\n    where kind != 9\n    select:",
        ),
        ("query result", passed),
        ("join other on other", "join passed on passed"),
        ("(other.v", "(passed.v"),
    ):
        source = source.replace(old, new)
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")
    assert run.code == 0, run.json
    sql = run.json["artifacts"][-1]["sql"]
    assert "    IF(`id` > 0, `v`, `__pietto_bare`) AS `v`\n" in sql
    outputs = re.findall(r"^    (.*) AS `(?:v|__pietto_bare)`,?$", sql, re.MULTILINE)
    asked = [item.startswith("CASE WHEN (`id` = `id`) THEN ") for item in outputs]
    assert asked == [asks, asks, False], sql
    assert EVERY_ROW not in sql


@pytest.mark.parametrize("flip", [False, True])
def test_mysql_keeps_an_or_arm_out_of_a_shared_lookup(
    tmp_path: Path, flip: bool
) -> None:
    """The lookup of v uses u.a + 0 even for rows for which t.id differs from u.a."""
    key = "v.id == u.a + 0"
    arms = (f"(t.id == u.a and {key})", f"({key} and v.k > 2)")
    on = " or ".join(reversed(arms) if flip else arms)
    source = (
        PUSHED
        + f"""query q:
    from t
    inner join u on t.k == u.k
    inner join v on {on}
    select i = t.id
"""
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")
    assert run.code == 0, run.json
    (artifact,) = run.json["artifacts"]
    sql = artifact["sql"]
    assert "COALESCE(`u`.`a`, `u`.`a`)" in sql, sql
    assert misread_equalities(sql) == [(1, 1)]


@pytest.mark.parametrize("flip", [False, True])
def test_mysql_keeps_the_key_of_a_shared_lookup_out_of_one_or_arm(
    tmp_path: Path, flip: bool
) -> None:
    lookup = "v.id == (u.id if u.id > 1 else 0)"
    arms = (f"(t.id == v.id and {lookup})", lookup)
    on = " or ".join(reversed(arms) if flip else arms)
    source = (
        PUSHED
        + f"""query q:
    from t
    inner join u on t.k == u.k
    inner join v on {on}
    where v.id == u.id
    select i = t.id
"""
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")
    assert run.code == 0, run.json
    (artifact,) = run.json["artifacts"]
    sql = artifact["sql"]
    assert "COALESCE(`v`.`id`, `v`.`id`)" in sql, sql
    assert misread_equalities(sql) == [(1, 1)]

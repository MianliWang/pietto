"""The SQL of the data rules of a file and of a project, `emit-sql --kind check`: what each kind of
rule writes on each target, what the statements count and select on planted tables, and what a
target refuses."""

from __future__ import annotations

from collections import Counter
from collections.abc import Callable, Sequence
from contextlib import closing
from datetime import datetime, timedelta
from decimal import Decimal
import hashlib
import json
from pathlib import Path
import re
import sqlite3
import sys
from typing import Any

import pytest

from _pietto_project_contract import unqualified
from _pietto_project_package import _TreePackage, _write_package_tree
import _pietto_sql_check_oracle as oracle
import _pietto_sql_check_project as checked
from _pietto_sql_emission_document import MYSQL_HINT
import _pietto_sql_instants as instants
import _pietto_sql_sqlite as sqlite
import pietto.cli as cli
from pietto.compiler import compile_all_sql, compile_sql

SHAPES = """enum Status: open, shut

shape Order:
    id: Int
    code: Text | None
    weight: Float | None
    order_key = unique(code, weight)

shape Line:
    code: Text | None
    status: Status | None

source orders: Order = {target}.table("orders")

source lines: Line = {target}.table("lines")

relationship OfOrder(l: Line, o: Order):
    l.code == o.code

check has_order:
    from lines
    ensure code is None or any(OfOrder(lines, o) for o in orders)
"""


# What SQLite's plan says of a parent whose own index gives the values.
BY_INDEX = " INDEX sqlite_autoindex_"


def _file(tmp_path: Path, target: str, source: str) -> Path:
    path = tmp_path / f"{target}.pietto"
    path.write_text(source.replace("{target}", target), encoding="utf-8")
    return path


def _emit(
    capsys: pytest.CaptureFixture[str], path: Path, target: str, *options: str
) -> tuple[int, str, str]:
    code = cli.main(
        ["emit-sql", str(path), "--dialect", target, "--kind", "check", *options]
    )
    out, err = capsys.readouterr()
    return code, out, err


def _statements(
    capsys: pytest.CaptureFixture[str], path: Path, target: str, *options: str
) -> dict[str, tuple[str, str]]:
    """The count and the rows statement of each rule, by name."""
    code, out, err = _emit(capsys, path, target, "--format", "json", *options)
    assert (code, err) == (0, ""), out
    checks = json.loads(out)["checks"]
    return {check["name"]: (check["sql"], check["rows_sql"]) for check in checks}


def _refusals(
    capsys: pytest.CaptureFixture[str], path: Path, target: str, *options: str
) -> list[str]:
    code, _, err = _emit(capsys, path, target, *options)
    assert code == 1
    return [line.removeprefix(f"{path}:") for line in err.splitlines()]


@pytest.mark.parametrize(
    ("target", "quote", "text", "label", "weight", "shown"),
    [
        (
            "postgres",
            '"',
            'CAST({0} AS text) COLLATE "C"',
            'CAST({0} AS text) COLLATE "C"',
            "{0}",
            "{0} + 0",
        ),
        (
            "mysql",
            "`",
            "{0} COLLATE utf8mb4_0900_bin",
            "{0} COLLATE utf8mb4_0900_bin",
            "CASE WHEN {0} = 0 THEN 0 ELSE {0} END",
            "CASE WHEN {0} = 0 THEN 0 ELSE {0} END",
        ),
        (
            "sqlite",
            "`",
            "{0} COLLATE BINARY",
            "{0} COLLATE BINARY",
            "{0}",
            "CASE WHEN {0} = 0 THEN {0} + 0 ELSE {0} END",
        ),
    ],
)
def test_each_fixed_shape_scans_its_source_and_compares_text_by_code_point(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    target: str,
    quote: str,
    text: str,
    label: str,
    weight: str,
    shown: str,
) -> None:
    code, sql, err = _emit(capsys, _file(tmp_path, target, SHAPES), target)
    assert (code, err) == (0, "")
    key, value = text.format('"s"."code"'), weight.format('"s"."weight"')
    repeated = f"""SELECT
    {key} AS "code",
    {shown.format('"s"."weight"')} AS "weight",
    COUNT(*) AS "rows"
FROM "orders" AS "s"
WHERE "s"."code" IS NOT NULL AND "s"."weight" IS NOT NULL
GROUP BY
    {key},
    {value}
HAVING COUNT(*) > 1"""
    absent = 'FROM "orders" AS "s"\nWHERE "s"."id" IS NULL'
    unknown = f"""FROM "lines" AS "s"
WHERE "s"."status" IS NOT NULL AND {label.format('"s"."status"')} NOT IN ('open', 'shut')"""
    absent_code = (
        f'CASE WHEN ({key}) IN (SELECT "q"."code" FROM "orders" AS "q") THEN 0 ELSE 1 END'
        if target == "sqlite"
        else 'NOT EXISTS (SELECT 1 FROM "orders" AS "q" WHERE '
        f"{text.format('"q"."code"')} = {key})"
    )
    orphan = f"""FROM "lines" AS "s"
WHERE "s"."code" IS NOT NULL AND {absent_code}"""
    order = (
        '    "s"."id" AS "id",\n    "s"."code" AS "code",\n    "s"."weight" AS "weight"'
    )
    line = '    "s"."code" AS "code",\n    "s"."status" AS "status"'
    count = 'SELECT COUNT(*) AS "violations"'
    expected = f"""-- not_null orders.id.not_null
{count}
{absent};

-- not_null orders.id.not_null rows
SELECT
{order}
{absent};

-- unique orders.order_key
{count}
FROM (
{repeated}
) AS "d";

-- unique orders.order_key rows
{repeated};

-- enum lines.status.enum.Status
{count}
{unknown};

-- enum lines.status.enum.Status rows
SELECT
{line}
{unknown};

-- check has_order
{count}
{orphan};

-- check has_order rows
SELECT
{line}
{orphan};
"""
    if target == "mysql":
        # Each statement pins its switches, and the rows that one counts are not a statement.
        expected = re.sub(
            "(?m)^SELECT(?=( |$))", f"SELECT {MYSQL_HINT}", expected
        ).replace(f"FROM (\nSELECT {MYSQL_HINT}", "FROM (\nSELECT")
        # The groups of a key are sorted.
        expected = re.sub(
            '(?m)^(SELECT.*)(?=\\n    "s"\\S* COLLATE)', r"\1 SQL_BIG_RESULT", expected
        )
    # `"C"` is the name of PostgreSQL's collation.
    assert sql == (expected if target == "postgres" else expected.replace('"', quote))


QUERIES = """type Small = Int ensure self < 10

shape Line:
    code: Text | None
    amount: Small | None
    cheap = check(amount < 5)

source lines: Line = postgres.table("lines")

check late:
    from lines
    select:
        code
        place = row_number() window(partition by code order by amount)
    ensure place == 1

check positive:
    from lines
    where code != "x"
    select:
        code
        amount
        running = sum(amount) window(partition by code order by amount)
    ensure amount > 0

check few:
    from lines
    group by code
    ensure count() < 3 and max(amount) > 1

check total:
    from lines
    where amount > 0
    select n = count()
    ensure n > 1
"""


def test_other_rules_are_queries_that_keep_what_is_not_true(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A violation is a row or a group where the condition is false or None: a filter of a scan, a
    test after a window that the condition reads, a test beside a window that it does not read, and
    a test of a group's outputs."""
    found = _statements(capsys, _file(tmp_path, "postgres", QUERIES), "postgres")
    fields = """SELECT
    "lines"."code" AS "code",
    "lines"."amount" AS "amount"
FROM "lines" AS "lines"
WHERE """
    rows = {
        "lines.amount.type.Small": fields
        + 'NOT COALESCE((("lines"."amount" IS NULL) OR ("lines"."amount" < 10)), FALSE)',
        "lines.cheap": fields + 'NOT COALESCE(("lines"."amount" < 5), FALSE)',
        "late": """SELECT
    "code",
    "place"
FROM (
SELECT
    "code" AS "code",
    ROW_NUMBER() OVER (PARTITION BY "code" ORDER BY "amount" ASC) AS "place"
FROM "lines"
) AS "__pietto_qualify"
WHERE
    NOT COALESCE(("place" = 1), FALSE)""",
        # A filter in the first WHERE would take rows from the running sum.
        "positive": """WITH "check body" AS (
SELECT
    "code" AS "code",
    "amount" AS "amount",
    COALESCE(CAST(SUM(CAST("amount" AS pg_catalog.int8)) OVER (PARTITION BY "code" ORDER BY "amount" ASC) AS pg_catalog.int8), 0) AS "running",
    "amount" > 0 AS "ensure test"
FROM "lines"
WHERE "code" <> 'x'
)
SELECT
    "code" AS "code",
    "amount" AS "amount",
    "running" AS "running"
FROM "check body"
WHERE NOT COALESCE("ensure test", FALSE)""",
        "few": """WITH "check body" AS (
SELECT
    "code" AS "code",
    COUNT(*) AS "ensure value 1",
    MAX("amount") AS "ensure value 2"
FROM "lines"
GROUP BY
    "code"
)
SELECT
    "code" AS "code",
    "ensure value 1" AS "ensure value 1",
    "ensure value 2" AS "ensure value 2"
FROM "check body"
WHERE NOT COALESCE((("ensure value 1" < 3) AND ("ensure value 2" > 1)), FALSE)""",
        "total": """WITH "check body" AS (
SELECT
    COUNT(*) AS "n"
FROM "lines"
WHERE "amount" > 0
)
SELECT
    "n" AS "n"
FROM "check body"
WHERE NOT COALESCE(("n" > 1), FALSE)""",
    }
    assert found == {
        name: (f'SELECT COUNT(*) AS "violations"\nFROM (\n{sql}\n) AS "d"', sql)
        for name, sql in rows.items()
    }


def test_sqlite_counts_and_selects_what_the_oracle_does(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Over tables with NULLs, duplicates, orphans, a zero of either sign and texts that a NOCASE
    column takes as equal, every rule, JOINs, windows and lets included, gives the oracle's
    violations, and each has some."""
    source = f"{oracle.MODEL}{oracle.WIDER}".replace("{table}", "sqlite.table")
    code, out, err = _emit(
        capsys, _file(tmp_path, "sqlite", source), "sqlite", "--format", "json"
    )
    assert (code, err) == (0, ""), out
    checks = json.loads(out)["checks"]
    planted: set[str] = set()
    with sqlite3.connect(":memory:") as database:
        database.executescript(oracle.SQLITE_DDL)
        for seed in range(200):
            data = oracle.plant(database, seed)
            expected = oracle.violations(data, True)
            assert (
                oracle.differences(
                    checks,
                    expected,
                    lambda check, member: database.execute(
                        str(check[member])
                    ).fetchall(),
                )
                == []
            ), seed
            planted |= {name for name, rows in expected.items() if rows}
    assert planted == {check["name"] for check in checks}


def test_the_postgres_statements_count_and_select_what_the_oracle_does(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The PostgreSQL statements of the same rules, whose SQL SQLite
    runs in process, once it has a collation of the name `C` and the types no schema; and MySQL
    emits the same rules."""
    source = f"{oracle.MODEL}{oracle.WIDER}"
    code, out, err = _emit(
        capsys,
        _file(tmp_path, "mysql", source.replace("{table}", "mysql.table")),
        "mysql",
    )
    assert (code, err) == (0, ""), out
    path = _file(tmp_path, "postgres", source.replace("{table}", "postgres.table"))
    code, out, err = _emit(capsys, path, "postgres", "--format", "json")
    assert (code, err) == (0, ""), out
    checks = json.loads(out.replace("pg_catalog.", ""))["checks"]
    planted: set[str] = set()
    with sqlite3.connect(":memory:") as database:
        database.create_collation(
            "C", lambda left, right: (left > right) - (left < right)
        )
        database.executescript(oracle.SQLITE_DDL)
        for seed in range(100):
            data = oracle.plant(database, seed)
            assert (
                oracle.differences(
                    checks,
                    oracle.violations(data, True),
                    lambda check, member: database.execute(
                        str(check[member])
                    ).fetchall(),
                )
                == []
            ), seed
            planted |= {
                name for name, rows in oracle.violations(data, True).items() if rows
            }
    assert planted == {check["name"] for check in checks}


def test_a_rule_that_the_target_cannot_state_is_refused_where_it_stands(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """One refusal for each such rule, beside the SQL of the others; `--name` selects one rule."""
    source = f"""{QUERIES}
check typical:
    from lines
    group by code
    ensure median(amount) < 5

check near:
    from lines
    select:
        code
        most = max(amount) window(order by amount range between 1 preceding and current row)
    ensure most == 1
"""
    path = _file(tmp_path, "sqlite", source.replace("postgres.table", "sqlite.table"))
    assert _refusals(capsys, path, "sqlite") == [
        "37:1 PIE-B1000 error: SQLite SQL emission refuses check rule typical. "
        "SQLite single-file SQL has no aggregate median yet",
        "42:1 PIE-B1000 error: SQLite SQL emission refuses check rule near. "
        "SQLite single-file SQL has no window frame of `range` with an offset yet",
    ]
    code, sql, err = _emit(capsys, path, "sqlite", "--name", "lines.cheap")
    assert (code, err) == (0, "")
    assert sql.startswith(
        "-- shape_check lines.cheap\nSELECT COUNT(*) AS `violations`\n"
    )
    assert sql.count(";\n") == 2


PAIR = """shape Item:
    id: Int
    a: Int
    b: Int
    note: Text | None

source items: Item = {target}.table("items")

check alone:
    from items
    ensure LARGER(a, b) < 5

check beside_a_field:
    from items
    ensure LARGER(a, b) < 5 or note == "x"

check selected:
    from items
    select id, top = LARGER(a, b)
    ensure top < 5 or note == "x"

check over_an_output:
    from items
    group by note
    select note, n = count()
    ensure LARGER(n, 2) < 3

check over_a_key:
    from items
    group by a
    ensure LARGER(a, 2) < 3

check over_an_aggregate:
    from items
    group by a
    ensure LARGER(sum(b), 9) < 10
"""


def test_a_check_of_the_larger_of_two_values_has_the_rows_of_its_conditional(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Its violating rows show the fields of a row or the key of a group, as any other's do."""
    forms = {
        "larger": PAIR.replace("LARGER", "max"),
        "either": re.sub(r"LARGER\((.+), (\w+)\)", r"(\1 if \1 > \2 else \2)", PAIR),
    }
    for target in ("postgres", "mysql"):
        for text in forms.values():
            assert len(_statements(capsys, _file(tmp_path, target, text), target)) == 9
    rows = [(1, 1, 2, "x"), (2, 9, 1, "x"), (3, 1, 9, None), (4, 9, 9, "y")]
    rows += [(5, 2, 2, "y"), (6, 0, 7, "y")]
    found: dict[str, dict[str, Any]] = {}
    with closing(sqlite3.connect(":memory:")) as database:
        database.execute("CREATE TABLE items (id INT, a INT, b INT, note TEXT)")
        database.executemany("INSERT INTO items VALUES (?, ?, ?, ?)", rows)
        for form, text in forms.items():
            path = _file(tmp_path, "sqlite", text)
            found[form] = {}
            for name, (count, listed) in _statements(capsys, path, "sqlite").items():
                if "." in name:
                    continue
                ((violations,),) = database.execute(count)
                cursor = database.execute(listed)
                shown = [column[0] for column in cursor.description]
                violating = sorted(cursor.fetchall(), key=repr)
                assert len(violating) == violations
                found[form][name] = (shown, violations, violating)
    # Over groups it is one value of each, and the conditional shows each aggregate that it reads.
    one, two = "ensure value 1", "ensure value 2"
    for name, once, each in (
        ("over_a_key", ([one], [(9, 9)]), ([], [(9,)])),
        (
            "over_an_aggregate",
            ([one], [(1, 11), (9, 10)]),
            ([one, two], [(1, 11, 11), (9, 10, 10)]),
        ),
    ):
        for form, (values, groups) in (("larger", once), ("either", each)):
            assert found[form].pop(name) == (["a", *values], len(groups), groups)
    assert found["larger"] == found["either"]
    assert {name: part[:2] for name, part in found["larger"].items()} == {
        "alone": (["id", "a", "b", "note"], 4),
        "beside_a_field": (["id", "a", "b", "note"], 3),
        "selected": (["id", "top"], 3),
        "over_an_output": (["note", "n"], 1),
    }


STORED = """enum Status: open, shut

shape Order:
    id: Int
    paid: Int
    due: Int
    price: Decimal(12, 2) | None
    status: Status | None
    ref: UUID | None
    at: Instant | None
    note: Json | None
    order_key = unique(id)

source orders: Order = sqlite.table("orders")

source older: Order = sqlite.table("older")

table recent:
    from orders
    where paid > 0
    select id, paid, due, price, status, ref, note

table past:
    from older
    select id, paid, due, price, status, ref, note

table both:
    union all recent, past

table last:
    from orders
    select id, paid, due, price, status, ref, note, place = row_number() window(order by id desc)
    qualify place < 9

"""


def test_a_sqlite_check_shows_each_column_that_it_does_not_read_as_it_is_stored(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A `max(a, b)` has the columns and the rows of the same rule without one, also over a type that
    the SQL of a file does not compute with."""
    window = (
        "from orders\n    select id, price, place = row_number() window(order by id)"
    )
    bodies = {
        "from orders": "",
        "from recent": "",
        "from both": "",
        "from last": "",
        "from recent\n    inner join orders on orders.id == recent.id": "orders.",
        "from orders\n    where any(old.id == orders.id for old in older)": "",
        window: "",
    }
    source = STORED
    for number, (body, of) in enumerate(bodies.items()):
        larger = f"max({of}paid, {of}due) > 5"
        for name, test in (
            ("pair", larger),
            ("plain", f"{of}paid > 5 or {of}due > 5"),
        ):
            source += f"check {name}_{number}:\n    {body}\n    ensure {test}\n\n"
    statements = _statements(capsys, _file(tmp_path, "sqlite", source), "sqlite")
    kept = (12.5, "open", "0F", "2026-01-02 03:04:05", '{"a": 1}')
    with closing(sqlite3.connect(":memory:")) as database:
        for table in ("orders", "older"):
            columns = "id INT, paid INT, due INT, price, status, ref, at, note"
            database.execute(f"CREATE TABLE {table} ({columns})")
        database.executemany(
            "INSERT INTO orders VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            [(1, 1, 9, *kept), (2, 1, 2, *kept), (3, 3, 5, "7.250", *[None] * 4)],
        )
        database.execute("INSERT INTO older SELECT * FROM orders WHERE id = 2")
        for number, body in enumerate(bodies):
            shown = {}
            for name in ("pair", "plain"):
                count, rows = statements[f"{name}_{number}"]
                found = database.execute(rows)
                names = [column[0] for column in found.description]
                shown[name] = (names, sorted(found.fetchall(), key=repr))
                violations = [(len(shown[name][1]),)]
                assert database.execute(count).fetchall() == violations, body
            assert shown["pair"] == shown["plain"], body
            names, rows = shown["pair"]
            assert {row[0] for row in rows} >= {2} and len(names) >= 3, body
            assert {row[names.index("price")] for row in rows if "price" in names} <= {
                12.5,
                "7.250",
            }, body


@pytest.mark.parametrize(
    ("table", "test"),
    [
        ("from orders\n    select id, price", "max(price, price) > 5"),
        (
            "from orders\n    select id, paid, price\n\ntable every:\n    union distinct rows, rows",
            "any(e.id == rows.paid for e in every)",
        ),
        (
            "from orders\n    group by id\n    select id, paid = 1, price = max(price)",
            "max(id, paid) > 5",
        ),
        (
            "from orders\n    select id, paid, price, place = row_number() window(order by id)\n"
            "    qualify place < 9 and price is not None",
            "max(id, paid) > 5",
        ),
    ],
    ids=["read", "compared", "computed", "tested"],
)
def test_a_sqlite_check_refuses_a_column_that_its_sql_would_compute_with(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], table: str, test: str
) -> None:
    source = f"{STORED}table rows:\n    {table}\n\ncheck c:\n    from rows\n    ensure {test}\n"
    path = _file(tmp_path, "sqlite", source)
    (refusal,) = _refusals(capsys, path, "sqlite", "--name", "c")
    assert "refuses check rule c. SQLite single-file SQL cannot use " in refusal
    assert " of type Decimal here. " in refusal


def test_the_larger_of_two_values_over_groups_reads_what_an_output_reads(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The condition over the groups reads neither the `let` of a number nor a key by another name
    than `group by` has; an output reads both."""
    source = """shape Item:
    id: Int
    a: Int
    b: Int

shape Part:
    of: Int

source items: Item = {target}.table("items")

source parts: Part = {target}.table("parts")

check over_a_number:
    from items
    let least = 3 * 3
    group by a
    ensure max(sum(b), least) < 10

check as_an_output:
    from items
    let least = 3 * 3
    group by a
    select a, top = max(sum(b), least)
    ensure top < 10

check over_a_key_by_another_name:
    from items
    inner join parts on parts.of == items.id
    group by of
    ensure max(count(), parts.of) < 3
"""
    found = {
        target: _statements(capsys, _file(tmp_path, target, source), target)
        for target in ("postgres", "mysql", "sqlite")
    }
    rows = [(1, 1, 2), (2, 9, 1), (3, 1, 9), (4, 9, 9), (5, 2, 2)]
    with closing(sqlite3.connect(":memory:")) as database:
        database.execute("CREATE TABLE items (id INT, a INT, b INT)")
        database.executemany("INSERT INTO items VALUES (?, ?, ?)", rows)
        database.execute(
            "CREATE TABLE parts AS SELECT 1 AS of UNION ALL VALUES (1), (4)"
        )
        shown = {
            name: [sorted(database.execute(sql).fetchall()) for sql in statements]
            for name, statements in found["sqlite"].items()
        }
    larger = [[(2,)], [(1, 11), (9, 10)]]
    assert shown["over_a_number"] == shown["as_an_output"] == larger
    assert shown["over_a_key_by_another_name"] == [[(1,)], [(4, 4)]]


PEOPLE = """shape Person:
    id: Int
    boss: Int | None
    pay: Int | None
    person_key = unique(id)

source people: Person = {target}.table("people")

relationship BossOf(p: Person, b: Person):
    p.boss == b.id

model people:
    chief = people on BossOf(people, chief)
    heads = count()

"""
PAID = [(1, None, 9), (2, 1, 3), (3, 2, 7), (4, 2, None), (5, 3, 2)]
# Each `group by`, and the place of the key that each read of it names.
KEY_READS = {
    "chief.pay, pay": {
        "pay": 1,
        "people.pay": 1,
        "chief.pay": 0,
        "people.chief.pay": 0,
    },
    "people.pay, chief.pay": {"pay": 0, "people.pay": 0, "chief.pay": 1},
    "people.chief.pay": {"pay": 0, "chief.pay": 0},
    "chief.chief.pay": {"pay": 0, "chief.chief.pay": 0, "people.chief.chief.pay": 0},
}


@pytest.mark.parametrize("select", ["", "    select n = heads\n"])
@pytest.mark.parametrize("test", ["{} > 5", "max({}, 0) > 5"])
def test_a_condition_over_groups_reads_the_key_that_it_names(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], test: str, select: str
) -> None:
    """`pay` is the field before it is the last name of a key over a path, in a pair as alone."""
    checks = [
        (f"c{number}_{place}", keys, read, key)
        for number, (keys, reads) in enumerate(KEY_READS.items())
        for place, (read, key) in enumerate(reads.items())
    ]
    source = PEOPLE + "".join(
        f"check {name}:\n    from people\n    group by {keys}\n{select}"
        f"    ensure {test.format(read)}\n\n"
        for name, keys, read, _ in checks
    )
    for target in ("postgres", "mysql"):
        assert _statements(capsys, _file(tmp_path, target, source), target)
    statements = _statements(capsys, _file(tmp_path, "sqlite", source), "sqlite")
    people = {person: (boss, pay) for person, boss, pay in PAID}

    def value(person: int | None, key: str) -> int | None:
        for _ in range(key.count("chief")):
            person = people.get(person, (None, None))[0]
        return people.get(person, (None, None))[1]

    with closing(sqlite3.connect(":memory:")) as database:
        database.execute("CREATE TABLE people (id INT, boss INT, pay INT)")
        database.executemany("INSERT INTO people VALUES (?, ?, ?)", PAID)
        for name, keys, read, place in checks:
            groups = {
                tuple(value(person, key) for key in keys.split(", "))
                for person in people
            }
            wrong = [group for group in groups if (group[place] or 0) <= 5]
            count, rows = statements[name]
            assert database.execute(count).fetchall() == [(len(wrong),)], (keys, read)
            if not select:
                found = [row[: len(wrong[0])] for row in database.execute(rows)]
                assert sorted(found, key=repr) == sorted(wrong, key=repr), (keys, read)


# Each the rest of a check over PEOPLE whose test calls its row ROW, and the rows that violate it. The
# path `chief`, the input `people` and an output are other values than a row of their name.
NAMED_ROWS: list[tuple[str, list[tuple[object, ...]]]] = [
    (
        "select id, wage = chief.pay\n"
        "    ensure any(ROW.pay == wage and ROW.id < 3 for ROW in people)",
        [(1, None), (5, 7)],
    ),
    (
        "select id, wage = chief.pay, rn = row_number() window(order by id)\n"
        "    ensure any(ROW.pay == wage and ROW.id < 3 for ROW in people)",
        [(1, None, 1), (5, 7, 5)],
    ),
    (
        "select id, later = people.id + 1\n"
        "    ensure any(ROW.id == later for ROW in people)",
        [(5, 6)],
    ),
    # The row has a field of the output's name.
    (
        "select id, pay\n    ensure any(ROW.pay == pay and ROW.id < 3 for ROW in people)",
        [(3, 7), (4, None), (5, 2)],
    ),
    (
        "inner join leads on leads.lead == people.boss\n    select id, gets\n"
        "    ensure any(ROW.gets == gets and ROW.lead < 3 for ROW in leads)",
        [(5, 7)],
    ),
    (
        "inner join leads on leads.lead == people.boss\n    select id, gets\n"
        "    ensure any(leads.gets == gets and leads.lead < 3 for leads in leads)",
        [(5, 7)],
    ),
    # A `let` of that name is an input, and no value.
    (
        "let pay = leads\n    inner join pay on pay.lead == people.boss\n    select id, pay\n"
        "    ensure any(ROW.pay == pay and ROW.id < 3 for ROW in people)",
        [(3, 7), (4, None), (5, 2)],
    ),
    # The row has the field that the output reads.
    (
        "let least = 5\n    select id, lead = boss, limit = least + id - id\n"
        "    ensure lead is None or any(ROW.id == lead and ROW.pay > limit for ROW in people)",
        [(3, 2, 5), (4, 2, 5)],
    ),
    (
        "select id, leads = any(p.boss == people.id for p in people)\n"
        "    ensure any(ROW.id == 1 and leads for ROW in people)",
        [(4, 0), (5, 0)],
    ),
    # The output calls a relationship with the row that the name of the test's row hides.
    (
        "let lead = people\n    inner join lead on BossOf(people, lead)\n"
        "    select id = people.id, paid = BossOf(people, lead) and lead.pay > 5\n"
        "    ensure any(ROW.id == 1 and paid for ROW in people)",
        [(3, 0), (4, 0)],
    ),
    # A row hides the output in its own parentheses alone.
    (
        "select id, wage = chief.pay\n"
        "    ensure wage > 5 and any(wage.id == 1 for wage in people)",
        [(1, None), (3, 3), (4, 3)],
    ),
]
NAMED_ROWS_OF_GROUPS: list[tuple[str, list[tuple[object, ...]]]] = [
    (
        "group by chief.pay\n    select wage = chief.pay, n = heads\n"
        "    ensure any(ROW.pay == wage and ROW.id < 3 for ROW in people)",
        [(7, 1), (None, 1)],
    ),
    (
        "group by pay\n    select pay, n = heads\n"
        "    ensure any(ROW.pay == people.pay and ROW.id < 3 for ROW in people)",
        [(2, 1), (7, 1), (None, 1)],
    ),
    (
        "group by chief.id\n    select lead = chief.id, pay = heads + 1\n"
        "    ensure any(ROW.id == pay and ROW.pay > 5 for ROW in people)",
        [(1, 2), (3, 2), (None, 2)],
    ),
]


@pytest.mark.parametrize("row", ["p", "chief", "people"])
def test_a_row_hides_another_name_in_its_own_test_alone(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], row: str
) -> None:
    """The output `wage` stays the pay of the chief, whatever the row beside it is called."""
    ungrouped = {f"rows{n}": case for n, case in enumerate(NAMED_ROWS)}
    groups = {
        f"groups{n}": case
        for n, case in enumerate(NAMED_ROWS_OF_GROUPS)
        # There `people.pay` would be the row's.
        if row != "people" or "== people.pay" not in case[0]
    }
    text = {
        name: f"check {name}:\n    from people\n    {body.replace('ROW', row)}\n\n"
        for name, (body, _) in (ungrouped | groups).items()
    }
    leads = "query leads:\n    from people\n    select lead = id, gets = pay\n\n"
    source = PEOPLE + leads + "".join(text.values())
    for target in ("postgres", "mysql"):
        assert _statements(capsys, _file(tmp_path, target, source), target)
    # A single SQLite file refuses a test beside groups.
    alone = PEOPLE + leads + "".join(text[name] for name in ungrouped)
    alone = _file(tmp_path, "sqlite", alone)
    single = _statements(capsys, alone, "sqlite")
    connector = checked.CONNECTORS["sqlite"].format("people")
    module = source.replace('{target}.table("people")', connector)
    fields = {"id": "Int", "boss": "Int?", "pay": "Int?"}
    entry = checked.source("sqlite", "main.pietto", "people", fields)
    root = checked.write(
        tmp_path / "p", {"main.pietto": module}, checked.contract("sqlite", entry)
    )
    found, refused = _project_checks(root, "sqlite")
    assert not refused
    with closing(sqlite3.connect(":memory:")) as database:
        database.execute("CREATE TABLE people (id INT, boss INT, pay INT)")
        database.executemany("INSERT INTO people VALUES (?, ?, ?)", PAID)
        for name, (_, violating) in (ungrouped | groups).items():
            statements = [(found[name]["sql"], found[name]["rows_sql"])]
            statements += [single[name]] if name in single else []
            for count, rows in statements:
                shown = sorted(database.execute(rows).fetchall(), key=repr)
                assert shown == violating, (name, rows)
                assert database.execute(count).fetchall() == [(len(violating),)], name


GROUPS_OF_PRICES = """shape Customer:
    id: Int
    boss: Int | None
    customer_key = unique(id)

shape Price:
    id: Int
    item: Int | None
    price: Int
    price_key = unique(id)

source customers: Customer = {target}.table("customers")

source prices: Price = {target}.table("prices")

def same(a: Int | None, b: Int | None) -> Bool | None:
    return a == b

"""
# What follows `from prices` of a check over groups, and the groups that violate it.
GROUP_TESTS: dict[str, tuple[str, list[tuple[object, ...]]]] = {
    "of_a_key": (
        "group by item\n    ensure any(c.id == item for c in customers)",
        [(4,), (None,)],
    ),
    "of_an_output": (
        "group by item\n    select boss = item\n    ensure any(c.id == boss for c in customers)",
        [(4,), (None,)],
    ),
    "of_a_total": (
        "group by item\n    select item, most = max(price)\n"
        "    ensure any(c.id == most for c in customers)",
        [(2, 9), (None, 9)],
    ),
    "of_an_extreme": (
        "group by item\n    ensure any(c.id == max(item, 2) for c in customers)",
        [(4,), (None,)],
    ),
    "denied": (
        "group by item\n    ensure not any(c.boss == item for c in customers)",
        [(1,), (2,)],
    ),
    "nested": (
        "group by item\n    ensure any(c.id == item and any(d.boss == c.id and d.id != item "
        "for d in customers) for c in customers)",
        [(4,), (None,)],
    ),
    "beside_others": (
        "group by item\n    ensure item is None or count() > 1 or "
        "any(c.id == item and c.boss is None for c in customers)",
        [(2, 1), (4, 1)],
    ),
    "in_a_choice": (
        "group by item\n"
        "    ensure any(c.id == item for c in customers) if count() == 1 else item is not None",
        [(4, 1), (None, 1)],
    ),
    "of_a_def": (
        "group by item\n    ensure any(same(c.id, item) for c in customers)",
        [(4,), (None,)],
    ),
    "of_a_let": (
        "let thing = item\n    group by thing\n    ensure any(c.id == thing for c in customers)",
        [(4,), (None,)],
    ),
    "of_a_join": (
        "inner join customers on customers.id == prices.item\n    group by customers.boss\n"
        "    ensure any(c.id == customers.boss for c in customers)",
        [(None,)],
    ),
    "hidden": (
        "group by item\n    ensure any(prices.id == item for prices in customers)",
        [(4,), (None,)],
    ),
}


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_a_server_reads_a_group_in_the_test_of_an_any_by_the_name_that_its_from_has(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    """SQLite runs the SQL of both servers in process. It too refuses a table that no `from` names."""
    long = f"a{'n' * 62}"
    tests = GROUP_TESTS | {long: GROUP_TESTS["of_a_key"]}
    source = GROUPS_OF_PRICES + "".join(
        f"check {name}:\n    from prices\n    {body}\n\n"
        for name, (body, _) in tests.items()
    )
    statements = _statements(capsys, _file(tmp_path, target, source), target)
    with closing(sqlite3.connect(":memory:")) as database:
        database.execute("CREATE TABLE customers (id INT, boss INT)")
        database.execute("INSERT INTO customers VALUES (1, NULL), (2, 1), (3, 2)")
        database.execute("CREATE TABLE prices (id INT, item INT, price INT)")
        database.execute(
            "INSERT INTO prices VALUES (1, 1, 2), (2, 1, 3), (3, 2, 9), (4, 4, 1), (5, NULL, 9)"
        )
        for name, (_, violating) in tests.items():
            count, rows = statements[name]
            shown = sorted(database.execute(rows).fetchall(), key=repr)
            assert shown == sorted(violating, key=repr), (name, rows)
            assert database.execute(count).fetchall() == [(len(violating),)], name


def test_a_sqlite_file_refuses_the_test_of_an_any_beside_groups(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    body, _ = GROUP_TESTS["of_a_key"]
    source = f"{GROUPS_OF_PRICES}check known:\n    from prices\n    {body}\n"
    path = _file(tmp_path, "sqlite", source)
    assert _refusals(capsys, path, "sqlite", "--name", "known") == [
        "19:1 PIE-B1000 error: SQLite SQL emission refuses check rule known. "
        "SQLite single-file SQL reads only fields of its source"
    ]


def test_a_let_is_no_key_that_only_ends_in_its_name(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """`zone` is the number 5 beside the key `customer.zone`, as in an output, and `qty` in a sum is
    the field beside an output of that name."""
    path = _file(
        tmp_path,
        "sqlite",
        """shape Customer:
    id: Int
    zone: Int
    customer_key = unique(id)

shape Order:
    id: Int
    customer_id: Int
    qty: Int

source customers: Customer = sqlite.table("customers")
source orders: Order = sqlite.table("orders")

model orders:
    customer = customers on customer.id == customer_id

check named:
    from orders
    let zone = 5
    group by customer.zone
    select z = customer.zone, q = sum(qty)
    ensure min(sum(qty), zone) == sum(qty)

check unnamed:
    from orders
    let zone = 5
    group by customer.zone
    ensure min(sum(qty), zone) == sum(qty)

check of_the_key:
    from orders
    let zone = customer.zone
    group by customer.zone
    ensure zone > 1

check beside_an_output:
    from orders
    let most = 5
    group by customer_id
    select customer_id, qty = sum(qty)
    ensure min(sum(qty), most) == sum(qty)
""",
    )
    statements = _statements(capsys, path, "sqlite")
    with closing(sqlite3.connect(":memory:")) as database:
        database.execute("CREATE TABLE customers AS SELECT 1 AS id, 1 AS zone")
        database.execute("INSERT INTO customers VALUES (2, 2)")
        database.execute(
            "CREATE TABLE orders AS SELECT 1 AS id, 1 AS customer_id, 5 AS qty"
        )
        database.execute("INSERT INTO orders VALUES (2, 2, 9)")
        found = {
            name: database.execute(rows).fetchall()
            for name, (_, rows) in statements.items()
            if "." not in name
        }
    assert found == {
        "named": [(2, 9)],
        "unnamed": [(2, 5, 9)],
        "of_the_key": [(1,)],
        "beside_an_output": [(2, 9)],
    }


def test_a_check_over_subtotals_has_the_total_among_its_violations(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The None of a total is no error of the check, whose condition is None there."""
    source = (
        PEOPLE
        + """check paid:
    from people
    group by rollup(boss, pay)
    ensure pay > 5

check paid_or_total:
    from people
    group by rollup(boss, pay)
    ensure grouping(pay) or pay > 5
"""
    )
    for target in ("postgres", "mysql"):
        assert _statements(capsys, _file(tmp_path, target, source), target)
    statements = _statements(capsys, _file(tmp_path, "sqlite", source), "sqlite")
    with closing(sqlite3.connect(":memory:")) as database:
        database.execute("CREATE TABLE people (id INT, boss INT, pay INT)")
        database.executemany("INSERT INTO people VALUES (?, ?, ?)", PAID)
        found = {
            name: sorted(database.execute(rows).fetchall(), key=repr)
            for name, (_, rows) in statements.items()
            if "." not in name
        }
    few = [(1, 3), (2, None), (3, 2)]
    totals = [(1, None), (2, None), (3, None), (None, None), (None, None)]
    assert found["paid"] == sorted(few + totals, key=repr)
    assert [row[:2] for row in found["paid_or_total"]] == sorted(few, key=repr)


def test_a_key_of_several_grouping_sets_is_one_key_of_a_check(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """With or without the name of the input before it. Without a `select` it is one output."""
    keys = "group by grouping sets((boss), (pay), (people.boss, people.pay))"
    source = f"""{PEOPLE}query leads:
    from people
    select lead = id, gets = pay

check joined:
    from people
    inner join leads on leads.lead == people.boss
    group by grouping sets((leads.gets), (boss, gets))
    select leads.gets, members = count()
    ensure gets > 5

check paid:
    from people
    {keys}
    select members = count()
    ensure grouping(pay) or pay > 5

check shown:
    from people
    {keys}
    ensure grouping(pay) or pay > 5
"""
    for target in ("postgres", "mysql"):
        assert _statements(capsys, _file(tmp_path, target, source), target)
    statements = _statements(capsys, _file(tmp_path, "sqlite", source), "sqlite")
    with closing(sqlite3.connect(":memory:")) as database:
        database.execute("CREATE TABLE people (id INT, boss INT, pay INT)")
        database.executemany("INSERT INTO people VALUES (?, ?, ?)", PAID)
        for name in ("paid", "shown"):
            assert database.execute(statements[name][0]).fetchall() == [(6,)]
        shown = database.execute(statements["shown"][1]).fetchall()
        joined = database.execute(statements["joined"][1]).fetchall()
    assert joined == [(3, 2), (3, 2)]
    each = [(1, 3), (2, None), (3, 2), (None, 3), (None, None), (None, 2)]
    assert Counter(shown) == Counter((*row, 0) for row in each)


def test_a_check_beside_a_float_window_runs_on_sqlite(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = """shape Line:
    code: Text
    weight: Float | None

source lines: Line = {target}.table("lines")

check light:
    from lines
    select:
        code
        weight
        running = sum(weight) window(partition by code order by weight)
    ensure weight < 2.0

check spelled:
    from lines
    select Code = weight, code
    ensure weight < 2.0
"""
    statements = _statements(capsys, _file(tmp_path, "sqlite", source), "sqlite")
    count, rows = statements["light"]
    with sqlite3.connect(":memory:") as database:
        database.execute("CREATE TABLE lines (code TEXT NOT NULL, weight REAL) STRICT")
        database.executemany(
            "INSERT INTO lines VALUES (?, ?)", [("a", 1.5), ("a", 2.5), ("b", None)]
        )
        assert database.execute(count).fetchall() == [(2,)]
        assert sorted(database.execute(rows).fetchall()) == [
            ("a", 2.5, 4.0),
            ("b", None, 0.0),
        ]
        # Without a derived table no SQL reads an output, so its letter case is free.
        count, rows = statements["spelled"]
        assert database.execute(count).fetchall() == [(2,)]
        assert sorted(database.execute(rows).fetchall(), key=str) == [
            (2.5, "a"),
            (None, "b"),
        ]


def test_a_check_pins_what_a_mysql_query_of_its_rows_pins(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The setting of a window that adds up Float values stands beside the switches of every
    statement, once in both statements."""
    source = """shape Line:
    code: Int
    weight: Float

source lines: Line = {target}.table("lines")

table first:
    from lines
    select:
        code
        running = avg(weight) window(order by code)
    order by code
    limit 3

check light:
    from lines
    let f = first
    full join f on f.code == lines.code
    select:
        a = lines.code
        b = f.running
    ensure b < 2.0

check plain:
    from lines
    select code
    ensure code < 2
"""
    checks = _statements(capsys, _file(tmp_path, "mysql", source), "mysql")
    both = MYSQL_HINT.replace(" */", " SET_VAR(windowing_use_high_precision=ON) */")
    for name, hint in (("light", both), ("plain", MYSQL_HINT)):
        for sql in checks[name]:
            assert (sql.count("/*+"), sql.count(hint)) == (1, 1), sql


def test_a_mysql_check_rechecks_stored_constants_when_it_writes_texts_apart(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A check of the missing rows reads the same tables as the preceding comparison."""
    joined = (
        "    from rows\n    left join m on m.id == rows.a\n"
        "    left join o on o.id == rows.b\n"
    )
    path = _file(
        tmp_path,
        "mysql",
        "shape Row:\n    id: Int\n    a: Int\n    b: Int\n"
        'source rows: Row = mysql.table("rows")\n'
        'table m:\n    from rows\n    select id, v = "a"\n'
        'table o:\n    from rows\n    select id, v = "A"\n'
        f"check equal:\n{joined}    ensure m.v == o.v\n"
        f"check missing:\n{joined}"
        "    where m.v is None or o.v is None\n    ensure rows.id == 1\n",
    )
    for sql in _statements(capsys, path, "mysql")["missing"]:
        assert sql.count("JSON_VALUE(") == 2
        assert sql.count("LIMIT 18446744073709551615") == 2, sql


def test_a_mysql_rule_writes_the_texts_apart_that_a_connection_takes_for_one(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A rule reads `kinds` with the texts of its own statement, whatever another rule wrote."""
    path = _file(
        tmp_path,
        "mysql",
        SHAPES
        + """
query kinds:
    from orders
    select code, kind = "open" if weight > 1.0 else "shut"

check either_open:
    from kinds
    ensure kind == "open" or kind == "Open"

check known_kind:
    from kinds
    ensure kind in ("open", "Shut")
""",
    )

    statements = _statements(capsys, path, "mysql")

    for sql in statements["either_open"]:
        assert """'["Open", 3]'""" in sql and "THEN 'open'" not in sql, sql
    for sql in statements["known_kind"]:
        assert "THEN 'open' ELSE 'shut'" in sql and "JSON_VALUE" not in sql, sql


@pytest.mark.parametrize(
    ("target", "source", "refusal"),
    [
        (
            "sqlite",
            "LIMIT: Int = 3\n\nshape T:\n    a: Int | None\n    ok = check(a > LIMIT)\n\n"
            'source t: T = {target}.table("t")\n',
            "5:5 PIE-B1000 error: SQLite SQL emission refuses shape_check rule t.ok. SQLite "
            "single-file SQL reads no top-level constant yet, and this file declares constant "
            "LIMIT",
        ),
        (
            "sqlite",
            "shape T:\n    code: UUID | None\n    key = unique(code)\n\n"
            'source t: T = {target}.table("t")\n',
            "3:5 PIE-B1000 error: SQLite SQL emission refuses unique rule t.key. SQLite "
            "single-file SQL has no key of field code of type UUID yet",
        ),
        (
            "mysql",
            'shape T:\n    a: Int | None\n\nsource t: T = {target}.table("t")\n'
            "\ncheck c:\n    from t\n    select a, A = a + 1\n    ensure a > 0\n",
            "6:1 PIE-B1000 error: MySQL SQL emission refuses check rule c. MySQL reads the "
            "outputs a and A of a derived table as one name; rename one of them",
        ),
        (
            "sqlite",
            'shape T:\n    a: Int\n    w: Float\n\nsource t: T = {target}.table("t")\n'
            "\ncheck c:\n    from t\n    select:\n        a\n"
            "        Mean = avg(w) window(partition by a)\n        mean = sum(w) window()\n"
            "    ensure a > 0\n",
            "7:1 PIE-B1000 error: SQLite SQL emission refuses check rule c. SQLite reads the "
            "outputs Mean and mean of a derived table as one name; rename one of them",
        ),
        (
            "sqlite",
            'shape T:\n    a: Int\n\nsource t: T = {target}.table("t")\n'
            "\ncheck c:\n    from t\n    group by a\n"
            "    select a, Total = sum(a), total = count()\n    ensure total > 1\n",
            "6:1 PIE-B1000 error: SQLite SQL emission refuses check rule c. SQLite reads the "
            "outputs Total and total of a derived table as one name; rename one of them",
        ),
        (
            "postgres",
            "type Small = Int ensure self < other\n\nshape T:\n    a: Small | None\n"
            '    other: Int | None\n\nsource t: T = {target}.table("t")\n',
            "1:32 PIE-S2102 error: Unknown field: other; the `ensure` of type Small reads only "
            "`self` and constants",
        ),
    ],
)
def test_a_rule_outside_the_targets_sql_names_its_limit(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    target: str,
    source: str,
    refusal: str,
) -> None:
    assert _refusals(capsys, _file(tmp_path, target, source), target) == [refusal]


def test_a_mysql_check_over_a_chain_has_the_limits_of_a_query(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """MySQL 8.4.13 answers both statements of the rule over ten steps with error 4169, and
    those over nine with rows."""
    steps = "".join(
        f"table t{n}:\n    from t{n - 1}\n    let b = t{n - 1}\n"
        f"    inner join b on t{n - 1}.id == b.id\n    select id = t{n - 1}.id, v = b.v\n\n"
        for n in range(1, 11)
    )
    source = (
        "shape T:\n    id: Int\n    v: Int | None\n    t_id = unique(id)\n\n"
        'source rows: T = mysql.table("t")\n\n'
        "table t0:\n    from rows\n    select id, v\n\n" + steps
    )
    rule = "check c{0}:\n    from t{0}\n    ensure v is None or v > -5\n\n"
    assert _statements(
        capsys, _file(tmp_path, "mysql", source + rule.format(9)), "mysql"
    )
    path = _file(tmp_path, "mysql", source + rule.format(10))
    (refusal,) = _refusals(capsys, path, "mysql")
    assert "MySQL SQL emission refuses check rule c10. " in refusal
    assert "and here more than 1024 times, the most that it takes" in refusal


def test_a_mysql_check_over_a_chain_of_extremes_nests_as_a_query_does(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """MySQL takes 64 SELECTs inside one another. Those around several `min` and `max` calls of one
    window are left out where a rule fits only without them."""
    for length, formed in ((31, 2 * 31), (32, 0), (62, 0)):
        steps = "".join(
            f"table t{n}:\n    from {'rows' if n == 0 else f't{n - 1}'}\n"
            "    let w = window(order by day)\n    select:\n        day\n"
            "        low = min(low) window w\n        high = max(high) window w\n\n"
            for n in range(length)
        )
        source = (
            "shape T:\n    day: Date\n    low: Int\n    high: Int\n\n"
            'source rows: T = mysql.table("t")\n\n' + steps
        )
        rule = f"check ordered:\n    from t{length - 1}\n    ensure low <= high\n"
        (root := tmp_path / str(length)).mkdir()
        path = _file(root, "mysql", source + rule)
        found = _statements(capsys, path, "mysql", "--name", "ordered")
        assert "".join(found["ordered"]).count("RANK()") == formed


def test_a_mysql_check_refuses_the_decimals_that_a_query_refuses(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """MySQL has no type of more than 30 decimal places (ERROR 1425), and an operation past nine
    words of nine digits drops some without an error; the other rules are still written."""
    past = "0.0000000000000000000000000000001"
    most = "MySQL holds at most 30 decimal places: "
    first = "round an operand first, round(x, n), such as round(a * b, 12) * c"
    rules = {
        "Decimal(id, 38, 31) > 0": f"{most}this `Decimal(...)` needs 31; write at most 30",
        f"coalesce(price, {past}) > 0": f"{most}this `coalesce` needs 31; "
        "round a value first, round(x, n)",
        "fine * fine > 1": f"{most}this `*` needs 32; {first}",
        "wide * wide * wide > 1": "MySQL computes Decimals in nine words of nine digits and "
        f"loses decimal places without an error past them: this `*` needs 10; {first}",
        f"(price > {past}) == flag": f"{most}a number of this comparison has 31",
        "quantile(fine, 0.0000000000000001) > 1": "Invalid arguments for aggregate quantile: "
        "q 0.0000000000000001 adds 16 decimal places to Decimal(30, 16); MySQL holds at most "
        "30: write fewer digits in q, convert the argument with Float(...), or select round(x, n) "
        "with fewer decimal places in an earlier query",
        "round(fine, 10) * fine > 1": None,
        # A number has the places that it is written with, and the `round` a type of 3.
        f"round(price / {past}, 3) > 0": None,
    }
    source = (
        "shape T:\n    id: Int | None\n    price: Decimal(10, 2) | None\n"
        "    fine: Decimal(30, 16) | None\n    wide: Decimal(38, 9) | None\n"
        '    flag: Bool | None\n\nsource t: T = {target}.table("t")\n'
    )
    for n, test in enumerate(rules):
        group = "    group by id\n    select id\n" if "quantile" in test else ""
        source += f"\ncheck c{n}:\n    from t\n{group}    ensure {test}\n"
    code, out, err = _emit(capsys, _file(tmp_path, "mysql", source), "mysql")
    assert code == 1
    assert [line.partition(" error: ")[2] for line in err.splitlines()] == [
        f"MySQL SQL emission refuses check rule c{n}. {refusal}"
        for n, refusal in enumerate(rules.values())
        if refusal
    ]
    assert re.findall("^-- check (\\S+)$", out, re.MULTILINE) == ["c6", "c7"]
    written = _statements(capsys, _file(tmp_path, "postgres", source), "postgres")
    assert list(written) == [f"c{n}" for n in range(len(rules))]


@pytest.mark.parametrize("target", ["postgres", "mysql", "sqlite"])
def test_a_files_values_have_no_rules_and_leave_those_of_its_sources(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    """`check` holds the literals of a VALUES body to their types, so no stored row is behind
    them, and a query that reads them relies on the rules of the sources only."""
    path = _file(
        tmp_path,
        target,
        """shape S:
    k: Int
    v: Int | None

source s: S = {target}.table("t")

table codes:
    values(k: Int, n: Text):
        1, "a"
        2, "b"

query q:
    let w:
        values(k: Int, n: Text):
            1, "a"
    from s
    inner join w on w.k == s.k
    inner join codes on codes.k == w.k
    select:
        k = s.k
        n = w.n
        m = codes.n

query only:
    from codes
    select k

check positive:
    from s
    ensure v > 0

check known:
    from codes
    ensure k > 0
""",
    )
    found = _statements(capsys, path, target)
    assert list(found) == ["s.k.not_null", "positive", "known"]
    assert all("values" not in rule for rule in found)
    for name, rules in (("q", ["s.k.not_null"]), ("only", [])):
        code, out, err = _emit(capsys, path, target, "--name", name, "--format", "json")
        assert (code, err) == (0, ""), out
        assert [check["name"] for check in json.loads(out)["checks"]] == rules


def test_an_output_named_as_a_let_or_a_long_name_keeps_the_rule_on_every_target(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A group key that is a `let` keeps its name, and no statement holds the name of its rule."""
    long = "a_name_of_forty_bytes_that_a_target_keeps"
    source = f"""type {long}_type = Text ensure self != ""

shape Line:
    {long}: {long}_type | None
    amount: Int | None

source {long}: Line = {{target}}.table("lines")

check {long}_{long}:
    from {long}
    let k = amount
    group by k
    ensure count() == 1
"""
    for target in ("postgres", "mysql", "sqlite"):
        found = _statements(capsys, _file(tmp_path, target, source), target)
        assert list(found) == [f"{long}.{long}.type.{long}_type", f"{long}_{long}"]
        for name, (count, rows) in found.items():
            assert name not in count + rows
        _, keys = found[f"{long}_{long}"]
        assert keys.replace("`", '"').count(' AS "k"') == 2


def test_a_join_without_a_select_names_no_output_that_a_target_cuts(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    field = "international_postal_code"
    source = f"""shape Address:
    id: Int
    {field}: Text | None

source customer_shipping_addresses_history_v2: Address = {{target}}.table("a")

source orders: Address = {{target}}.table("b")

check same_code:
    from orders
    let c = customer_shipping_addresses_history_v2
    inner join c on orders.id == c.id
    inner join customer_shipping_addresses_history_v2 on orders.id == customer_shipping_addresses_history_v2.id
    ensure orders.{field} == c.{field}
"""
    for target, quote in (("postgres", '"'), ("mysql", "`")):
        path = _file(tmp_path, target, source)
        _, rows = _statements(capsys, path, target)["same_code"]
        names = [
            line.rsplit(" AS ", 1)[1].rstrip(",").strip(quote)
            for line in rows.split("\nFROM ", 1)[0].splitlines()[1:]
        ]
        assert names == [
            "orders.id",
            f"orders.{field}",
            "c.id",
            f"c.{field}",
            "customer_shipping_addresses_history_v2.id",
            "output 6",
        ]


def test_the_rules_of_a_wide_file_are_emitted_in_batches(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """As many rules times fields as several analyses hold: each rule has its own statements, in
    catalog order, as `--name` writes them."""
    fields = [f"f{index}" for index in range(250)]
    source = (
        "type Pos = Int ensure self > 0\n\nshape S:\n"
        + "".join(f"    {field}: Pos | None\n" for field in fields)
        + '\nsource s: S = {target}.table("s")\n'
    )
    path = _file(tmp_path, "postgres", source)
    found = _statements(capsys, path, "postgres")
    assert list(found) == [f"s.{field}.type.Pos" for field in fields]
    selected = ",\n".join(f'    "s"."{field}" AS "{field}"' for field in fields)
    for field, (count, rows) in zip(fields, found.values(), strict=True):
        assert rows == (
            f'SELECT\n{selected}\nFROM "s" AS "s"\nWHERE NOT COALESCE('
            f'(("s"."{field}" IS NULL) OR ("s"."{field}" > 0)), FALSE)'
        )
        assert count == f'SELECT COUNT(*) AS "violations"\nFROM (\n{rows}\n) AS "d"'


Query = Callable[[dict[str, Any], str], list[tuple[object, ...]]]


def _project_checks(root: Path, target: str) -> tuple[dict[str, Any], dict[str, str]]:
    """The one check of each verified rule of a project, by name, and the detail of each other."""
    emitted = compile_all_sql(
        root,
        kind="check",
        dialect=target,
        emission_contract="contract.json",
    )
    batch = json.loads(emitted.document)
    assert batch["failure"] is None, batch
    verified, refused = {}, {}
    for item in batch["items"]:
        document, name = item["document"], item["owner"]["name"]
        if document["status"] == "VERIFIED":
            (verified[name],) = document["checks"]
        else:
            refused[name] = document["blockers"][0]["subject"]["detail"]
    status = "BLOCKED" if refused else "VERIFIED"
    assert (emitted.status, batch["status"]) == (status, status)
    return verified, refused


def _duckdb_query(database: Any) -> Query:
    """A query of a statement over the views `pietto_arrow_N` of the sources that its check lists,
    whose columns take one number after the other."""

    def query(check: dict[str, Any], member: str) -> list[tuple[object, ...]]:
        first = 0
        for position, source in enumerate(
            check["sources" if member == "sql" else "rows_sources"]
        ):
            table = source["relation"]["name"]
            columns = [
                row[0] for row in database.execute(f"DESCRIBE main.{table}").fetchall()
            ]
            renamed = ", ".join(
                f'"{column}" AS "c{first + at}"' for at, column in enumerate(columns)
            )
            database.execute(
                f"CREATE OR REPLACE TEMP VIEW pietto_arrow_{position} AS "
                f"SELECT {renamed} FROM main.{table}"
            )
            first += len(columns)
        return [
            tuple(str(value) if hasattr(value, "isoformat") else value for value in row)
            for row in database.execute(check[member]).fetchall()
        ]

    return query


@pytest.mark.parametrize("target", ["duckdb", "sqlite"])
def test_a_projects_rules_count_and_select_what_the_oracle_does(
    tmp_path: Path, target: str
) -> None:
    """Over 200 seeded pairs of tables each verified rule of the two modules, a declared one or
    one of a shape, a type or a contract's domain, gives the oracle's violations."""
    checks, refused = _project_checks(checked.project(tmp_path, target), target)
    assert refused == {}
    query: Query
    if target == "sqlite":
        database: Any = sqlite3.connect(":memory:")
        database.executescript(oracle.SQLITE_DDL.replace(" kind ", " c_kind "))
        query = lambda check, member: database.execute(check[member]).fetchall()  # noqa: E731
    else:
        database = pytest.importorskip("duckdb").connect()
        ddl = re.sub("COLLATE NOCASE", "", oracle.SQLITE_DDL)
        ddl = re.sub("INTEGER", "BIGINT", ddl).replace("born TEXT", "born DATE")
        database.execute(ddl.replace("REAL", "DOUBLE"))
        query = _duckdb_query(database)
    planted: set[str] = set()
    for seed in range(200):
        data = oracle.tables(seed)
        for table, rows in data.items():
            database.execute(f"DELETE FROM {table}")
            for row in rows:
                places = ", ".join("?" * len(row))
                database.execute(
                    f"INSERT INTO {table} VALUES ({places})", [*row.values()]
                )
        expected = {
            name: rows
            for name, rows in checked.violations(target, data).items()
            if name not in refused
        }
        wrong = oracle.differences([*checks.values()], expected, query)
        assert wrong == [], seed
        planted |= {name for name, rows in expected.items() if rows}
    never = {name for name in checks if name.endswith(".domain")}
    assert planted == set(checks) - never | {
        "children.age.domain",
        "children.amount.domain",
    }


def test_a_projects_check_counts_by_the_relationships_that_it_imports(
    tmp_path: Path,
) -> None:
    model = """shape Row:
    id: Int
    paid: Bool
    amount: Int

source rows: Row = sqlite.table("rows")

relationship Paid(r: Row):
    r.paid

relationship Due(r: Row):
    Paid(r) and r.amount > 10

relationship Same(a, b: Row):
    a.id == b.id

export (source rows, relationship Paid, relationship Due, relationship Same)
"""
    rules = """from "model.pietto" import (
    source rows,
    relationship Paid,
    relationship Due as open,
    relationship Same,
)

check paid:
    from rows
    where Paid(rows)
    ensure amount > 100

check due:
    from rows
    where open(rows)
    select id
    ensure amount > 100

check tested:
    from rows
    where any(Same(rows, r) and Paid(r) for r in rows)
    select id
    ensure amount > 100

check joined:
    let other = rows
    from rows
    inner join other on Same(rows, other)
    where open(other)
    select id = rows.id
    ensure rows.amount > 100
"""
    fields = {"id": "Int", "paid": "Bool", "amount": "Int"}
    entry = checked.source("sqlite", "model.pietto", "rows", fields)
    modules = {"model.pietto": model, "rules.pietto": rules}
    root = checked.write(tmp_path / "p", modules, checked.contract("sqlite", entry))
    checks, refused = _project_checks(root, "sqlite")
    assert refused == {}
    with closing(sqlite3.connect(":memory:")) as database:
        database.execute("CREATE TABLE rows (id INT, paid INT, amount INT)")
        database.execute(
            "INSERT INTO rows VALUES (1, 1, 50), (2, 1, 150), (3, 0, 20), (4, 1, 5)"
        )
        found = {
            name: sorted(database.execute(check["rows_sql"]).fetchall())
            for name, check in checks.items()
            if "." not in name
        }
    assert found == {
        "paid": [(1, 1, 50), (4, 1, 5)],
        "due": [(1,)],
        "tested": [(1,), (4,)],
        "joined": [(1,)],
    }


@pytest.mark.parametrize("target", ["duckdb", "sqlite"])
def test_a_domain_rule_finds_each_value_that_the_storage_holds_outside_the_domain(
    tmp_path: Path, target: str
) -> None:
    checks, refused = _project_checks(checked.domains(tmp_path, target), target)
    # DuckDB's JSON test takes texts that are no JSON, such as `NaN`.
    unproven = {"boxed_json.value.domain": "check_condition_not_admitted"}
    assert refused == (unproven if target == "duckdb" else {})
    tables = checked.domain_tables(target)
    # Any column of a SQLite table can hold a value of another type.
    fields = ("id", "value") if target == "sqlite" else ("value",)
    assert {name for name in checks if name.endswith(".domain")} == {
        f"{table}.{field}.domain" for table in tables for field in fields
    }
    query: Query
    if target == "sqlite":
        database: Any = sqlite3.connect(":memory:")
        query = lambda check, member: database.execute(check[member]).fetchall()  # noqa: E731
    else:
        database = pytest.importorskip("duckdb").connect()
        query = _duckdb_query(database)
    for table, (statements, outside) in tables.items():
        for statement in statements:
            database.execute(statement)
        check = checks[f"{table}.value.domain"]
        assert query(check, "sql") == [(len(outside),)], table
        assert {row[0] for row in query(check, "rows_sql")} == outside, table


def test_the_domain_rule_of_a_mysql_integer_starts_from_its_type(
    tmp_path: Path,
) -> None:
    """A BIGINT UNSIGNED holds more than an Int, and MySQL reads 24 beside a YEAR as 2024."""
    stated = {
        "code": ("my_uint", 0, 2**32 - 1),
        "level": ("my_utinyint", 1, 255),
        "owner": ("my_ubigint", 0, 2**63 - 1),
        "made": ("my_year", 1901, 2155),
    }
    shape = "".join(f"    {name}: Int\n" for name in stated)
    entry = checked.source(
        "mysql", "main.pietto", "stock", dict.fromkeys(stated, "Int")
    )
    for field, (kind, least, most) in zip(
        entry["fields"], stated.values(), strict=True
    ):
        field["representation"]["storage"] = {"kind": kind}
        whole = {"kind": "int_range", "min": str(least), "max": str(most)}
        field["representation"]["domain"] = whole
    main = f'shape Stock:\n{shape}\nsource stock: Stock = mysql.table("stock")\n'
    root = checked.write(
        tmp_path / "p", {"main.pietto": main}, checked.contract("mysql", entry)
    )
    checks, _ = _project_checks(root, "mysql")
    found = {
        name.split(".")[1]: check["sql"].partition(" WHERE ")[2]
        for name, check in checks.items()
        if name.endswith(".domain")
    }
    assert found == {
        "level": "`s`.`level` IS NOT NULL AND (`s`.`level` < 1)",
        "owner": "`s`.`owner` IS NOT NULL AND (`s`.`owner` > 9223372036854775807)",
        "made": "`s`.`made` IS NOT NULL AND (CAST(`s`.`made` AS SIGNED) < 1901)",
    }


_FIRST, _LAST = "1000-01-01 00:00:00", "9999-12-31 23:59:59.499999"


@pytest.mark.parametrize(
    ("target", "storage", "column", "values"),
    [
        (
            "duckdb",
            0,
            "TIMESTAMPTZ",
            (
                (f"'{_FIRST}+00'", True),
                (f"'{_LAST}+00'", True),
                ("'0999-12-31 23:59:59.999999+00'", False),
                ("'9999-12-31 23:59:59.5+00'", False),
                ("'infinity'", False),
            ),
        ),
        (
            "sqlite",
            0,
            "TEXT",
            (
                (f"'{_FIRST}.000000'", True),
                (f"'{_LAST}'", True),
                (f"'{_FIRST}'", False),
                ("'2024-02-30 00:00:00.000000'", False),
                ("'2024-02-29T00:00:00.000000'", False),
                ("'9999-12-31 23:59:59.500000'", False),
            ),
        ),
        (
            "sqlite",
            1,
            "INTEGER",
            (
                ("-30610224000000000", True),
                ("253402300799499999", True),
                ("-30610224000000001", False),
                ("253402300799500000", False),
            ),
        ),
    ],
)
def test_the_domain_rule_of_an_instant_finds_each_value_outside_its_range(
    tmp_path: Path,
    target: str,
    storage: int,
    column: str,
    values: tuple[tuple[str, bool], ...],
) -> None:
    root = tmp_path / "project"
    instants.project(root, target, "    from rows\n    select id\n", instant=storage)
    check = _project_checks(root, target)[0]["rows.at.domain"]
    query: Query
    if target == "sqlite":
        database: Any = sqlite3.connect(":memory:")
        query = lambda check, member: database.execute(check[member]).fetchall()  # noqa: E731
    else:
        database = pytest.importorskip("duckdb").connect()
        database.execute("SET TimeZone = 'America/New_York'")
        query = _duckdb_query(database)
    database.execute(
        f'CREATE TABLE rows (id INTEGER, "at" {column}, bt {column}, ts TEXT, n INTEGER, m INTEGER)'
    )
    for at, (value, _) in enumerate(values):
        database.execute(f'INSERT INTO rows (id, "at") VALUES ({at}, {value})')
    outside = {at for at, (_, inside) in enumerate(values) if not inside}
    assert query(check, "sql") == [(len(outside),)]
    assert {row[0] for row in query(check, "rows_sql")} == outside


@pytest.mark.parametrize(
    ("target", "storage", "ends"),
    [
        ("postgres", 0, [f"TIMESTAMPTZ '{end}+00'" for end in (_FIRST, _LAST)]),
        ("mysql", 0, [f"TIMESTAMP '{end}'" for end in (_FIRST, _LAST)]),
        # The type itself ends in 1970 and 2038.
        ("mysql", 1, []),
    ],
)
def test_the_domain_rule_of_an_instant_names_utc_on_a_server(
    tmp_path: Path, target: str, storage: int, ends: list[str]
) -> None:
    environment = (instants.ZONE,) if storage == 1 else ()
    query = "    from rows\n    select id\n"
    instants.project(tmp_path, target, query, instant=storage, environment=environment)
    checks = _project_checks(tmp_path, target)[0]
    (check,) = (c for name, c in checks.items() if name.endswith(".at.domain"))
    assert re.findall(r"TIMESTAMP(?:TZ)? '[^']*'", check["sql"]) == ends
    if target == "mysql":  # `IS NULL` is true for the zero date of a NOT NULL column.
        (null,) = (c for name, c in checks.items() if name.endswith(".at.not_null"))
        assert null["sql"].endswith("<=> NULL")


@pytest.mark.parametrize(
    ("target", "storage", "most", "tested"),
    [
        ("postgres", {"kind": "pg_text"}, 40, True),
        ("postgres", {"kind": "pg_text"}, 2**30 - 1, False),
        ("postgres", {"kind": "pg_varchar", "length": 40}, 39, True),
        ("postgres", {"kind": "pg_varchar", "length": 40}, 40, False),
        ("postgres", {"kind": "pg_varchar", "length": None}, 40, True),
        ("postgres", {"kind": "pg_varchar", "length": None}, 2**30 - 1, False),
        ("postgres", {"kind": "pg_char", "length": 40}, 39, True),
        ("postgres", {"kind": "pg_char", "length": 40}, 40, False),
        ("mysql", {"kind": "my_varchar", "length": 40}, 39, True),
        ("mysql", {"kind": "my_varchar", "length": 40}, 40, False),
        ("mysql", {"kind": "my_char", "length": 40}, 39, True),
        ("mysql", {"kind": "my_char", "length": 40}, 40, False),
        # Its length is in bytes.
        ("mysql", {"kind": "my_text", "length": 65535}, 16383, True),
        ("mysql", {"kind": "my_text", "length": 65535}, 65535, False),
    ],
)
def test_the_domain_rule_of_a_text_counts_where_its_column_holds_more(
    tmp_path: Path, target: str, storage: dict[str, Any], most: int, tested: bool
) -> None:
    """`char(n)` compares no trailing space, and CHAR_LENGTH counts none."""
    document = checked.contract(
        target,
        checked.source(
            target,
            "main.pietto",
            "items",
            {"id": "Int", "code": "Text?"},
            {"code": {"max_characters": most}},
        ),
    )
    document["sources"][0]["fields"][1]["representation"]["storage"] = storage
    text = (
        "shape Item:\n    id: Int\n    code: Text | None\n    code_key = unique(code)\n\n"
        f"source items: Item = {checked.CONNECTORS[target].format('items')}\n"
    )
    root = checked.write(tmp_path / "p", {"main.pietto": text}, document)
    checks, refused = _project_checks(root, target)
    assert refused == {}
    names = {"items.id.not_null", "items.code_key"}
    assert set(checks) == names | ({"items.code.domain"} if tested else set())
    if tested:
        quote = {"postgres": '"', "mysql": "`"}[target]
        for statement in ("sql", "rows_sql"):
            assert re.search(
                rf"CHAR_LENGTH\([^()]*{quote}code{quote}\) > {most}\b",
                checks["items.code.domain"][statement],
            )


@pytest.mark.parametrize(
    ("storage", "column", "values"),
    [
        (
            "sqlite_decimal_integer",
            "INTEGER",
            ((999999, True), (-999999, True), (1000000, False), (-1000000, False)),
        ),
        (
            "sqlite_decimal_real",
            "REAL",
            (
                (9999.99, True),
                (-9999.99, True),
                (1.15, True),
                (-0.0, True),
                (10000.0, False),
                (1.005, False),
                (0.1 + 0.2, False),
                (1e300, False),
                (float("inf"), False),
            ),
        ),
    ],
)
def test_a_decimal_domain_rule_reads_the_storage_that_the_contract_names(
    tmp_path: Path, storage: str, column: str, values: tuple[tuple[object, bool], ...]
) -> None:
    root = checked.domains(tmp_path, "sqlite")
    written = root / "contract.json"
    text = written.read_text("utf-8").replace("sqlite_decimal_text", storage)
    written.write_text(text, "utf-8")
    check = _project_checks(root, "sqlite")[0]["boxed_decimal.value.domain"]
    database = sqlite3.connect(":memory:")
    database.execute(f"CREATE TABLE boxed_decimal (id INTEGER, value {column}) STRICT")
    rows = [*enumerate(value for value, _ in values), (len(values), None)]
    database.executemany("INSERT INTO boxed_decimal VALUES (?, ?)", rows)
    outside = {at for at, (_, inside) in enumerate(values) if not inside}
    assert database.execute(check["sql"]).fetchall() == [(len(outside),)]
    assert {row[0] for row in database.execute(check["rows_sql"])} == outside


@pytest.mark.parametrize("storage", ["integer", "text", "real"])
def test_a_decimal_domain_rule_reads_the_declared_bounds(
    tmp_path: Path, storage: str
) -> None:
    document = sqlite.contract(
        sqlite.source_entry("orders", (("id", "Int", False),)),
    )
    bounds = sqlite.decimal_representation(storage, 6, 2, min="-1.50", max="100.00")
    document["sources"][0]["fields"].append(
        {"ordinal": 1, "name": "price", "column": "price", "representation": bounds}
    )
    module = (
        "shape Order:\n    id: Int\n    price: Decimal(6, 2)\n\n"
        'source orders: Order = sqlite.table("orders")\n'
    )
    root = sqlite.write(tmp_path / "p", module, document, "")
    check = _project_checks(root, "sqlite")[0]["orders.price.domain"]
    values = ("-1.50", "-1.51", "0.00", "100.00", "100.01")
    kept = {
        "integer": [int(Decimal(v).scaleb(2)) for v in values],
        "text": list(values),
        "real": [float(v) for v in values],
    }[storage]
    column = {"integer": "INTEGER", "text": "TEXT", "real": "REAL"}[storage]
    with closing(sqlite3.connect(":memory:")) as database:
        database.execute(f"CREATE TABLE orders (id INTEGER, price {column}) STRICT")
        database.executemany("INSERT INTO orders VALUES (?, ?)", enumerate(kept))
        assert database.execute(check["sql"]).fetchall() == [(2,)]
        assert {row[0] for row in database.execute(check["rows_sql"])} == {1, 4}


def test_a_mysql_check_reads_its_values_as_a_query_of_the_file_does(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Beside a DATE MySQL keeps the time that a bare text holds."""
    path = _file(
        tmp_path,
        "mysql",
        "shape Sale:\n    id: Int\n    day: Date\n\n"
        'source sales: Sale = mysql.table("sales")\n\n'
        "table days:\n    from sales\n    select id, day\n\n"
        "check later:\n    from days\n"
        '    ensure day != "2024-02-01 10:00:00" and day != "2024-02-02"\n',
    )
    for statement in _statements(capsys, path, "mysql")["later"]:
        assert "`day` <> DATE '2024-02-01'" in statement


def test_a_mysql_check_finds_the_rows_of_its_tables_as_a_query_does(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """By the `!=` of an `Any` under `not` MySQL would test each pair of rows."""
    path = _file(
        tmp_path,
        "mysql",
        "shape Row:\n    id: Int\n    code: Any\n\n"
        'source a: Row = mysql.table("a")\nsource b: Row = mysql.table("b")\n\n'
        "table pairs:\n    from a\n    inner join b on not (a.id != b.code)\n"
        "    select id = a.id\n\n"
        "check positive:\n    from pairs\n    ensure id > 0\n",
    )
    for statement in _statements(capsys, path, "mysql")["positive"]:
        assert " ON (`a`.`id` + 0) = `b`.`code` AND " in statement, statement


def _beside_a_query(
    name: str, relation: str, select: str, ensure: str, where: str = ""
) -> str:
    """The check `NAME`, and `low_NAME`, the query of the rows that violate it."""
    first, tests = (f"    where {where}\n", f"{where} and ") if where else ("", "")
    return (
        f"\ncheck {name}:\n    from {relation}\n{first}    select {select}\n"
        f"    ensure {ensure}\n\n"
        f"query low_{name}:\n    from {relation}\n"
        f"    where {tests}not coalesce({ensure}, False)\n    select {select}\n"
    )


def _as_queries(
    capsys: pytest.CaptureFixture[str], path: Path, target: str
) -> dict[str, tuple[str, str]]:
    """The statements of each check of `_beside_a_query`, whose rows have the SQL of the query."""
    checks = _statements(capsys, path, target)
    assert cli.main(["emit-sql", str(path), "--dialect", target, "--format=json"]) == 0
    artifacts = json.loads(capsys.readouterr().out)["artifacts"]
    # The number in a generated name counts over the statements of a run.
    alias = re.compile(r"_pietto_(value_|first)\d*")
    queries = {item["name"]: alias.sub("o", item["sql"]) for item in artifacts}
    checks = {name: both for name, both in checks.items() if f"low_{name}" in queries}
    for name, (_, rows) in checks.items():
        assert alias.sub("o", rows) == queries[f"low_{name}"], name
    return checks


@pytest.mark.parametrize("target", ["postgres", "mysql", "sqlite"])
def test_a_check_computes_its_values_for_the_rows_of_an_equal_query(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    """A database can divide for a row before it tests the row or takes a branch."""
    source = """shape Order:
    id: Int
    kind: Text
    price: Int
    order_key = unique(id)

source orders: Order = {target}.table("orders")

table paid:
    from orders
    where not starts_with(lower(trim(kind)), "free")
    select id, share = 100 / price

table shares:
    from orders
    select:
        id
        price
        known = any(o.price == orders.id for o in orders)
        share = 100 / price
    order by id

table priced:
    from orders
    where not starts_with(lower(trim(kind)), "free")
    select id, price

table others:
    from orders
    where id < 0
    select id, price

table together:
    union all priced, others
"""
    is_paid = 'not starts_with(lower(trim(kind)), "free")'
    branch = "known if price == 0 else share > 1"
    source += _beside_a_query("of_rows", "orders", "id", "100 / price > 1", is_paid)
    source += _beside_a_query("of_a_table", "paid", "id", "share > 1")
    source += _beside_a_query("of_a_branch", "shares", "id", branch)
    source += _beside_a_query("of_a_union", "together", "id", "100 / price > 1")
    checks = _as_queries(capsys, _file(tmp_path, target, source), target)
    expected = dict.fromkeys(checks, [3]) | {"of_a_branch": [2, 3]}
    assert len(expected) == 4
    if target != "sqlite":
        return
    with closing(sqlite3.connect(":memory:")) as database:
        database.execute("CREATE TABLE orders (id INTEGER, kind TEXT, price INTEGER)")
        database.executemany(
            "INSERT INTO orders VALUES (?, ?, ?)",
            [(1, "full", 10), (2, "Free trial", 0), (3, "full", 200)],
        )
        for name, violations in expected.items():
            count, rows = checks[name]
            assert database.execute(count).fetchall() == [(len(violations),)]
            assert [row[0] for row in database.execute(rows)] == violations


@pytest.mark.parametrize("target", ["postgres", "mysql", "sqlite"])
def test_a_check_over_an_asof_join_computes_the_rows_of_the_equal_query(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    """Its `where`, and the LIMIT of a page, choose the rows before the JOIN: another divides by 0."""
    source = """shape Order:
    id: Int
    item: Int
    at: Timestamp
    amount: Int
    order_key = unique(id)

shape Price:
    item: Int
    at: Timestamp
    price: Int
    price_key = unique(item, at)

source orders: Order = {target}.table("orders")

source prices: Price = {target}.table("prices")

table priced:
    from orders
    asof left join prices on prices.item == orders.item and prices.at <= orders.at
    select orders.id, orders.item, orders.at, prices.price, share = 100 / orders.amount

table priced_again:
    from priced
    asof left join prices on prices.item == priced.item and prices.at <= priced.at
    select priced.id, priced.share, prices.price

table page:
    from orders
    asof left join prices on prices.item == orders.item and prices.at <= orders.at
    select orders.id, share = 100 / prices.price
    order by orders.id desc
    limit 1
"""
    is_known = "price is not None"
    source += _beside_a_query("of_a_table", "priced", "id, share", is_known, "id == 3")
    source += _beside_a_query(
        "of_two", "priced_again", "id, share", is_known, "id == 3"
    )
    source += _beside_a_query("of_a_page", "page", "id, share", "share > 1")
    source += _beside_a_query(
        "of_its_own",
        "priced\n    asof left join prices"
        " on prices.item == priced.item and prices.at <= priced.at",
        "priced.id",
        "prices.price is not None",
        "not any(p.item == priced.item for p in prices)",
    )
    checks = _as_queries(capsys, _file(tmp_path, target, source), target)
    violations = {
        "of_a_table": (3, 0),
        "of_two": (3, 0),
        "of_a_page": (3, None),
        "of_its_own": (3,),
    }
    assert checks.keys() == violations.keys()
    if target != "sqlite":
        return
    days = [f"2024-01-0{day} 00:00:00.000000" for day in (1, 2, 3, 4)]
    with closing(sqlite3.connect(":memory:")) as database:
        # By the key SQLite reads the last order first, and no other.
        database.execute(
            "CREATE TABLE orders (id INTEGER PRIMARY KEY, item INT, at TEXT, amount INT)"
        )
        database.execute("CREATE TABLE prices (item INT, at TEXT, price INT)")
        database.executemany(
            "INSERT INTO orders VALUES (?, ?, ?, ?)",
            [(1, 1, days[1], 10), (2, 1, days[2], 0), (3, 9, days[3], 200)],
        )
        database.execute("INSERT INTO prices VALUES (1, ?, 0)", (days[0],))
        for name, (count, rows) in checks.items():
            assert database.execute(count).fetchall() == [(1,)], name
            assert database.execute(rows).fetchall() == [violations[name]], name


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_a_check_is_written_from_the_tables_that_it_reads_alone(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    """The rows of each page stand in a relation `__pietto_first`. One for each page of the file would give
    `top` and `low` other names, and work that grows with the rules times the tables."""
    source = """shape Order:
    id: Int
    item: Int
    at: Date
    price: Int
    order_key = unique(id)
    price_key = unique(item, at)

source orders: Order = {target}.table("orders")

"""
    for name in ("top", "low"):
        source += f"""table {name}:
    from orders
    let p = orders
    asof left join p on p.item == orders.item and p.at <= orders.at
    select orders.id, p.price
    order by orders.id
    limit 9

check of_{name}:
    from {name}
    select id
    ensure price > 0

"""
    statements = _statements(capsys, _file(tmp_path, target, source), target)
    top, low = ([*statements[f"of_{name}"]] for name in ("top", "low"))
    assert "__pietto_first" in top[0]
    assert low == [sql.replace("top", "low") for sql in top]


@pytest.mark.parametrize(
    ("chosen", "guarded"),
    [
        (
            "    where any(p.id == full.id for p in payments)\n"
            "    select id, kind, price, share\n",
            ["share", "part"],
        ),
        # The filter of `full` stands below the window, as its quotient does.
        (
            "    select id, kind, price, share\n"
            "    qualify row_number() window(partition by kind order by id) == 1\n",
            ["part"],
        ),
    ],
    ids=["any", "qualify"],
)
def test_a_postgres_check_divides_for_no_row_that_a_test_leaves_out(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], chosen: str, guarded: list[str]
) -> None:
    """With an `OFFSET 0`, as a query has it, `chosen` would divide for each of its rows, also for one
    that `real` or the `or` leaves out."""
    source = f"""shape Order:
    id: Int
    kind: Text
    price: Int
    order_key = unique(id)

source orders: Order = postgres.table("orders")

source payments: Order = postgres.table("payments")

table full:
    from orders
    where not starts_with(lower(trim(kind)), "free")
    select id, kind, price, share = 100 / price

table chosen:
    from full
{chosen}
table real:
    from chosen
    where not starts_with(lower(trim(kind)), "test")
    select id, price, share, part = 10 / price

check high:
    from real
    select id
    ensure price == 0 or share > 1 and part > 1
"""
    path = _file(tmp_path, "postgres", source)
    for sql in _statements(capsys, path, "postgres")["high"]:
        assert "OFFSET" not in sql, sql
        assert re.findall(r'/ "price"\) ELSE NULL END AS "(\w+)"', sql) == guarded, sql


_ORDERS = """shape Order:
    id: Int
    kind: Text
    price: Int
    order_key = unique(id)

source orders: Order = {target}.table("orders")

source refunds: Order = {target}.table("refunds")

"""


@pytest.mark.parametrize("kind", ["left", "inner"])
def test_a_postgres_check_chooses_its_rows_before_an_asof_join(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], kind: str
) -> None:
    """The window of the JOIN reads each row that the condition leaves, and computes each `share` that
    stands behind it. So the test of `quotes` stays from `share`, and beside a quotient of the rule itself
    the rows before the JOIN are those that violate the rule or divide by 0, and a row whose
    divisor is None only if it violates the rule."""
    source = """shape Order:
    id: Int
    item: Int
    price: Int
    parts: Int | None
    at: Timestamp
    order_key = unique(id)

shape Quote:
    item: Int
    at: Timestamp
    quote: Int
    quote_key = unique(item, at)

source orders: Order = postgres.table("orders")

source quotes: Quote = postgres.table("quotes")

table priced:
    from orders
    select id, item, at, price, parts, share = 100 / price, twice = 200 / price
"""
    known = "any(o.id == priced.item for o in orders)"
    rules = {
        "of_a_column": "share > 1",
        "of_a_quotient": "100 / price > 1",
        "of_both": "100 / price > share",
        "beside_an_any": f"100 / price > 1 or {known}",
        "of_none": "parts is None or 100 / parts > 1",
    }
    for name, ensure in rules.items():
        source += f"""
check {name}:
    from priced
    asof {kind} join quotes on quotes.item == priced.item and quotes.at <= priced.at
    where quotes.quote > 0
    select id
    ensure {ensure}
"""
    statements = _statements(capsys, _file(tmp_path, "postgres", source), "postgres")
    guard = (
        'CASE WHEN ("priced"."price" = 0) THEN TRUE ELSE (NOT COALESCE({}, FALSE)) END'
    )
    quotient = '(CAST(100 AS bigint) / "priced"."price")'
    tests = {
        "of_a_column": 'NOT COALESCE(("priced"."share" > 1), FALSE)',
        "of_a_quotient": guard.format(f"({quotient} > 1)"),
        "of_both": guard.format(f'({quotient} > "priced"."share")'),
        "beside_an_any": guard.format(
            f"(({quotient} > 1) OR EXISTS (SELECT 1 FROM "
        ).split(", FALSE")[0],
        "of_none": guard.replace('"price"', '"parts"').format(
            '(("priced"."parts" IS NULL) OR ((CAST(100 AS bigint) / "priced"."parts") > 1))'
        ),
    }
    for name, test in tests.items():
        for sql in statements[name]:
            before, _, behind = sql.partition(
                'FROM "__pietto_asof" AS "__pietto_earlier"'
            )
            assert f'FROM "priced" AS "priced"\nWHERE {test}' in before, sql
            assert sql.count('FROM "priced" AS') == 1, sql
            assert ("THEN COALESCE(" in behind) == (name != "of_a_column"), sql


def test_a_postgres_check_beside_an_asof_join_reads_a_table_once(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """PostgreSQL stores a table that a statement reads twice, with each `part` of it, also of a zone 0."""
    source = """shape Order:
    id: Int
    item: Int
    price: Int
    at: Timestamp
    order_key = unique(id)

shape Quote:
    item: Int
    at: Timestamp
    quote: Int
    quote_key = unique(item, at)

shape Owner:
    id: Int
    zone: Int
    owner_key = unique(id)

source orders: Order = postgres.table("orders")

source quotes: Quote = postgres.table("quotes")

source owners: Owner = postgres.table("owners")

table known:
    from owners
    select id, zone, part = 100 / zone

check paid:
    from orders
    asof left join quotes on quotes.item == orders.item and quotes.at <= orders.at
    where quotes.quote > 0 and orders.id < 200
    select orders.id
    ensure 100 / orders.price > 1 and not any(k.id == orders.item for k in known)
"""
    statements = _statements(capsys, _file(tmp_path, "postgres", source), "postgres")
    for sql in statements["paid"]:
        before, _, behind = sql.partition('FROM "__pietto_asof" AS "__pietto_earlier"')
        assert before.count('FROM "known" AS') == 1, sql
        assert 'FROM "known" AS' not in behind, sql


def test_a_postgres_check_over_a_sorted_table_tests_no_other_table_in_a_guard(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """PostgreSQL computes `shares` by itself, and tests in it only a condition that reads no other."""
    tables = """table shares:
    from orders
    select id, kind, price, share = 100 / price
    order by id

table paid:
    from shares
    inner join refunds on refunds.id == shares.id
    where refunds.price > 0
    select shares.id, shares.price, shares.share

table full:
    from shares
    where not starts_with(lower(trim(kind)), "free")
    select id, price, share

"""
    checks = "".join(
        f"check of_{name}:\n    from {name}\n    select id\n"
        "    ensure price == 0 or share > 1\n\n"
        for name in ("paid", "full")
    )
    path = _file(tmp_path, "postgres", _ORDERS + tables + checks)
    statements = _statements(capsys, path, "postgres")
    for name, guards in (("of_paid", 0), ("of_full", 1)):
        for sql in statements[name]:
            assert sql.count("ELSE NULL END") == guards, sql


def test_a_postgres_check_with_a_where_finds_the_rows_of_a_union_by_an_index(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Behind an `OFFSET 0` PostgreSQL reads each row of the union for one `id`."""
    tables = "".join(
        f"table {name}:\n    from {source}\n    where price > 0\n    select id, price\n\n"
        for name, source in (("sold", "orders"), ("returned", "refunds"))
    )
    tables += """table both:
    union all sold, returned

table one:
    from both
    where id == 7
    select id, share = 100 / price

check of_each:
    from both
    select id
    ensure 100 / price > 1

check of_one:
    from both
    where id == 7
    select id
    ensure 100 / price > 1

check of_a_table:
    from one
    select id
    ensure share > 1
"""
    path = _file(tmp_path, "postgres", _ORDERS + tables)
    statements = _statements(capsys, path, "postgres")
    for name, fences in (("of_each", 1), ("of_one", 0), ("of_a_table", 0)):
        for sql in statements[name]:
            assert sql.count("OFFSET 0") == fences, sql


def test_a_guard_has_postgres_store_no_table_of_a_check(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Three reads of `share` behind the tests of both branches would make `shown` so large that PostgreSQL
    is to store it. It would then divide for a price of 0 before the `where` leaves the row out."""
    source = f"""{_ORDERS.format(target="postgres")}table shown:
    from orders
    select id, price, share = 100 / price

check nested:
    from shown
    where price != 0
    select id
    ensure (id > 0 if id < 100 else share != 0 and share < 50) if any(r.id == shown.id for r in refunds) else share != 5
"""
    path = _file(tmp_path, "postgres", source)
    for sql in _statements(capsys, path, "postgres")["nested"]:
        assert "MATERIALIZED" not in sql, sql
        assert 'CAST(100 AS bigint) / "price" AS "share"' in sql, sql
        assert 'WHERE ("price" <> 0) AND (NOT (CASE WHEN ("price" <> 0) THEN' in sql


def test_a_check_beside_an_any_divides_for_no_row_that_a_test_leaves_out(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """MySQL stores a table that shows an `any(...)`, and SQLite the table below one that also divides. So
    neither `shares` nor `real` repeats the one of the rule; `marked` does, which MySQL stores anyway."""
    known = "any(r.id == {0}.id for r in refunds)"
    source = f"""{_ORDERS}table shares:
    from orders
    select id, price, share = 100 / price

table marked:
    from orders
    select id, price, share = 100 / price, known = {known.format("orders")}

table paid:
    from orders
    where kind != "test"
    select id, price, share = 100 / price

table real:
    from paid
    where price != 0
    select id, share, part = 10 / price

check of_shares:
    from shares
    select id
    ensure price == 0 or (True if {known.format("shares")} else share > 1)

check of_marked:
    from marked
    select id
    ensure price == 0 or (True if known else share > 1)

check of_real:
    from real
    select id
    ensure part > 1 if {known.format("real")} else share > 1
"""
    mysql = _statements(capsys, _file(tmp_path, "mysql", source), "mysql")
    for name, tests in (("of_shares", 1), ("of_marked", 2)):
        for sql in mysql[name]:
            assert sql.count("EXISTS (") == tests, sql
    sqlite = _statements(capsys, _file(tmp_path, "sqlite", source), "sqlite")
    with closing(sqlite3.connect(":memory:")) as database:
        for table in ("orders", "refunds"):
            database.execute(f"CREATE TABLE {table} (id INTEGER, kind TEXT, price INT)")
        database.execute(
            "INSERT INTO orders VALUES (1, 'full', 10), (2, 'full', 0), (3, 'full', 200)"
        )
        database.execute("INSERT INTO refunds VALUES (1, 'full', 10)")
        for name, violations in (("of_shares", [3]), ("of_real", [1, 3])):
            count, rows = sqlite[name]
            assert database.execute(count).fetchall() == [(len(violations),)], name
            assert [row[0] for row in database.execute(rows)] == violations, name


@pytest.mark.parametrize("mode", ["file", "project"])
def test_a_sqlite_check_compares_two_values_for_no_row_that_a_test_leaves_out(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], mode: str
) -> None:
    """With the comparison in the `where` SQLite would divide for each row of `shares` first."""
    text = """shape Order:
    id: Int
    price: Int
    order_key = unique(id)

source orders: Order = CONNECTOR

table shares:
    from orders
    where id != 4
    select id, price, share = 100 / price

check larger:
    from shares
    where price != 0
    select id
    ensure max(share, 1) > 5

check clamped:
    from shares
    where price != 0
    select id
    ensure max(0, min(share, 50)) > 5

check either:
    from shares
    select id
    ensure price == 0 or max(share, 1) > 5
"""
    names = ("larger", "clamped", "either")
    if mode == "file":
        text = text.replace("CONNECTOR", 'sqlite.table("orders")')
        found = _statements(capsys, _file(tmp_path, "sqlite", text), "sqlite")
        checks = {name: found[name] for name in names}
    else:
        text = text.replace("CONNECTOR", checked.CONNECTORS["sqlite"].format("orders"))
        entry = checked.source(
            "sqlite", "main.pietto", "orders", {"id": "Int", "price": "Int"}
        )
        contract = checked.contract("sqlite", entry)
        root = checked.write(tmp_path, {"main.pietto": text}, contract)
        emitted, refused = _project_checks(root, "sqlite")
        assert not refused
        checks = {
            name: (emitted[name]["sql"], emitted[name]["rows_sql"]) for name in names
        }
    with closing(sqlite3.connect(":memory:")) as database:
        database.execute("CREATE TABLE orders (id INTEGER PRIMARY KEY, price INTEGER)")
        database.execute("INSERT INTO orders VALUES (1, 10), (2, 0), (3, 200), (4, 1)")
        for name, (count, rows) in checks.items():
            assert database.execute(count).fetchall() == [(1,)], name
            assert database.execute(rows).fetchall() == [(3,)], name


def test_the_count_of_a_sqlite_check_divides_for_no_other_rows(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Below a COUNT SQLite can compute each row of a `union all`, a sorted table or a JOIN before it
    tests one."""
    source = "shape Order:\n    id: Int\n    price: Int\n\n"
    source += "".join(
        f'source {name}: Order = sqlite.table("{name}")\n\n'
        for name in ("orders", "gifts", "refunds")
    )
    for name, relation, last in (
        ("shares", "orders", ""),
        ("more", "gifts", ""),
        ("ranked", "orders", "    order by price\n"),
    ):
        select = "    select id, price, share = 100 / price\n"
        source += f"table {name}:\n    from {relation}\n{select}{last}\n"
    source += "table together:\n    union all shares, more\n\n"
    source += "table named:\n    from orders\n    select id, price\n"
    joined = "orders\n    left join gifts on gifts.id == orders.id"
    rules = {
        "together": "True if price == 0 else share > 9",
        "ranked": "True if price == 0 else share > 9",
        joined: "True if orders.price == 0 else 100 / orders.price > 9",
        "orders": "True if price == 0 else 100 / price > 9",
        "named": "price < 11",
    }
    for number, (relation, condition) in enumerate(rules.items()):
        of = relation.split()[0]
        test = f"not any(r.id == {of}.id for r in refunds)"
        source += _beside_a_query(
            f"rule_{number}", relation, f"{of}.id", condition, test
        )
    statements = _as_queries(capsys, _file(tmp_path, "sqlite", source), "sqlite")
    with closing(sqlite3.connect(":memory:")) as database:
        for table in ("orders", "gifts", "refunds"):
            database.execute(f"CREATE TABLE {table} (id INTEGER, price INTEGER)")
        database.execute("INSERT INTO orders VALUES (1, 10), (2, 0), (3, 200)")
        database.execute("INSERT INTO gifts VALUES (4, 10)")
        for number, relation in enumerate(rules):
            count, rows = statements[f"rule_{number}"]
            assert database.execute(rows).fetchall() == [(3,)], relation
            assert database.execute(count).fetchall() == [(1,)], relation
            # Over one source, or with no value that can fail, SQLite may count in an index alone.
            assert ("LIMIT -1" in count) == (number < 3), count


def test_the_count_of_a_sqlite_projects_rule_divides_for_no_other_rows(
    tmp_path: Path,
) -> None:
    """The count tests each row in the SELECT that counts, over a table that SQLite stores."""
    connector = checked.CONNECTORS["sqlite"].format("orders")
    text = f"""shape Order:
    id: Int
    price: Int
    order_key = unique(id)

source orders: Order = {connector}

table shares:
    from orders
    where id != 4
    select id, price, share = 100 / price

check high:
    from shares
    select id
    ensure id == 1 if price == 0 else share > 1
"""
    entry = checked.source(
        "sqlite", "main.pietto", "orders", {"id": "Int", "price": "Int"}
    )
    root = checked.write(
        tmp_path, {"main.pietto": text}, checked.contract("sqlite", entry)
    )
    found, refused = _project_checks(root, "sqlite")
    assert not refused
    with closing(sqlite3.connect(":memory:")) as database:
        database.execute("CREATE TABLE orders (id INTEGER PRIMARY KEY, price INTEGER)")
        database.executemany(
            "INSERT INTO orders VALUES (?, ?)", [(1, 0), (2, 0), (3, 200), (4, 1)]
        )
        assert database.execute(found["high"]["rows_sql"]).fetchall() == [(2,), (3,)]
        assert database.execute(found["high"]["sql"]).fetchall() == [(2,)]


def test_each_check_of_a_mysql_file_is_written_as_it_is_alone(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Each check computes `top` in a relation of its own, which has one name in the SQL of all."""
    computed = {
        "most": "max(price)",
        "total": "sum(price)",
        "average": "avg(price)",
        "number": "count()",
    }
    path = _file(
        tmp_path,
        "mysql",
        "shape Item:\n    id: Int\n    grp: Int\n    price: Decimal(12, 2)\n"
        "    item_key = unique(id)\n\n"
        'source items: Item = mysql.table("items")\n'
        'source raw = mysql.table("raw")\n\n'
        "check place:\n    from items\n"
        "    select id, top = row_number() window(order by id)\n    ensure top == 1\n\n"
        "check first:\n    from items\n"
        "    select id, top = sum(price) window(order by id)\n    ensure top == 1\n\n"
        "check empty:\n    from items\n    select id, top = None\n"
        "    ensure coalesce(top, id) == 1\n\n"
        "check masked:\n    from raw\n    select id, top = None, m = coalesce(top, id)\n"
        "    ensure m == 1\n\n"
        + "\n".join(
            f"check {name}:\n    from items\n    group by grp\n"
            f"    select grp, top = {value}\n    ensure coalesce(top, grp) == 1\n"
            for name, value in computed.items()
        ),
    )
    statements = _statements(capsys, path, "mysql")
    names = ["place", "first", "empty", "masked", *computed]
    assert set(names) <= set(statements)
    for name in names:
        assert _statements(capsys, path, "mysql", "--name", name) == {
            name: statements[name]
        }
    # Only a rank is never below 1.
    assert "`top` <= 1" in statements["place"][1]
    assert "`top` = 1" in statements["first"][1]
    assert "COALESCE(NULL, `id`) = 1" in statements["empty"][1]
    # A source without a shape: its column `top` is not the output `top`.
    assert "COALESCE(`top`, `id`) = 1" in statements["masked"][1]


def test_a_mysql_references_check_repeats_the_equality_of_two_floats(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The columns may be DECIMALs of other digits, which a hash JOIN of MySQL compares in the
    digits of one of them: 25000000000 is then the 9999999999.99 of a DECIMAL(12,2)."""
    path = _file(
        tmp_path,
        "mysql",
        "shape Price:\n    amount: Float\n    price_key = unique(amount)\n\n"
        "shape Line:\n    id: Int\n    amount: Float\n\n"
        'source prices: Price = mysql.table("prices")\n'
        'source lines: Line = mysql.table("lines")\n\n'
        "relationship Priced(line: Line, price: Price):\n"
        "    line.amount == price.amount\n\n"
        "check has_price:\n    from lines\n"
        "    ensure any(Priced(lines, p) for p in prices)\n",
    )
    q, s = (
        f"CASE WHEN `{a}`.`amount` = 0 THEN 0 ELSE `{a}`.`amount` END" for a in "qs"
    )
    for statement in _statements(capsys, path, "mysql")["has_price"]:
        assert f"WHERE {q} = {s} AND COALESCE({q} = {s}))" in statement


def _priced(root: Path, child: str, parent: tuple[str, int, int]) -> dict[str, Any]:
    """The check that each `a` of `lines` is a `p` of `prices`, two Decimals of a SQLite file: `a`
    in the storage `child` with 8 digits and 2 places, `p` in the storage and digits `parent`."""
    module = (
        "shape Line:\n    id: Int\n    a: Decimal(8, 2) | None\n    line_key = unique(id)\n\n"
        "shape Price:\n    p: Decimal(DIGITS)\n    price_key = unique(p)\n\n"
        'source lines: Line = sqlite.table("lines")\n'
        'source prices: Price = sqlite.table("prices")\n\n'
        "relationship Priced(line: Line, price: Price):\n    line.a == price.p\n\n"
        "check priced:\n    from lines\n"
        "    ensure a is None or any(Priced(lines, x) for x in prices)\n"
    )
    storage, precision, scale = parent
    entries = [
        sqlite.source_entry(name, fields)
        for name, fields in (("lines", (("id", "Int", False),)), ("prices", ()))
    ]
    for entry, name, kept_as in (
        (entries[0], "a", sqlite.decimal_representation(child, 8, 2, True)),
        (entries[1], "p", sqlite.decimal_representation(storage, precision, scale)),
    ):
        at = len(entry["fields"])
        entry["fields"].append(
            {"ordinal": at, "name": name, "column": name, "representation": kept_as}
        )
    text = module.replace("DIGITS", f"{precision}, {scale}")
    checks, refused = _project_checks(
        sqlite.write(root, text, sqlite.contract(*entries), ""), "sqlite"
    )
    assert refused == {} and checks["priced"]["form"] == "references"
    return checks["priced"]


@pytest.mark.parametrize(
    ("child", "parent"),
    [("", ""), (" COLLATE RTRIM", ""), ("", " COLLATE RTRIM")],
)
def test_a_references_check_compares_a_decimal_text_by_its_characters(
    tmp_path: Path, child: str, parent: str
) -> None:
    """As a Text, whatever the collation of either column: `5.00 ` is no number of the parent."""
    check = _priced(tmp_path / "p", "text", ("text", 8, 2))
    with closing(sqlite3.connect(":memory:")) as database:
        database.execute(f"CREATE TABLE lines (id INTEGER, a TEXT{child})")
        database.execute(f"CREATE TABLE prices (p TEXT{parent} UNIQUE)")
        database.execute("INSERT INTO lines VALUES (1, '5.00'), (2, '5.00 ')")
        database.execute("INSERT INTO prices VALUES ('5.00')")
        assert database.execute(check["sql"]).fetchall() == [(1,)]
        assert database.execute(check["rows_sql"]).fetchall() == [(2, "5.00 ")]


@pytest.mark.parametrize("child", ["integer", "text", "real"])
@pytest.mark.parametrize("parent", ["integer", "text", "real"])
def test_a_references_check_compares_the_values_of_two_decimal_storages(
    tmp_path: Path, child: str, parent: str
) -> None:
    """One number is not one stored value in another storage or at another scale: 5.00 is kept as
    500 at two places and as 5000 at three. The parent's index finds it."""

    def kept(storage: str, value: str, scale: int) -> object:
        exact = Decimal(value)
        assert (whole := exact.scaleb(scale)) == int(whole)
        return {
            "integer": int(whole),
            "text": f"{exact:.{scale}f}",
            "real": float(exact),
        }[storage]

    declared = {"integer": "INTEGER", "text": "TEXT", "real": "REAL"}
    for precision, scale in ((8, 2), (9, 3), (6, 0)):
        root = tmp_path / str(scale)
        check = _priced(root, child, (parent, precision, scale))
        with closing(sqlite3.connect(":memory:")) as database:
            database.execute(
                f"CREATE TABLE lines (id INTEGER, a {declared[child]}) STRICT"
            )
            database.execute(
                f"CREATE TABLE prices (p {declared[parent]} UNIQUE) STRICT"
            )
            # 0.05, 50.00 and 5.01 have no price, though a price is kept as 5 and as 5000, and 5 is
            # 5.01 without its decimal places.
            rows = ("5.00", "-7.00", "0.05", "50.00", None, "5.01", "-0.01")
            database.executemany(
                "INSERT INTO lines VALUES (?, ?)",
                [(i, v and kept(child, v, 2)) for i, v in enumerate(rows)],
            )
            database.executemany(
                "INSERT INTO prices VALUES (?)",
                [(kept(parent, v, scale),) for v in ("5", "-7", "5000", "500", "0")],
            )
            assert database.execute(check["sql"]).fetchall() == [(4,)]
            rows_sql = check["rows_sql"]
            assert {row[0] for row in database.execute(rows_sql)} == {2, 3, 5, 6}
            plan = database.execute(f"EXPLAIN QUERY PLAN {rows_sql}").fetchall()
            assert any(BY_INDEX in step[3] for step in plan), plan


@pytest.mark.parametrize("twice", [False, True])
@pytest.mark.parametrize(("kind", "day"), [("Date", "DATE"), ("Timestamp", "DATETIME")])
def test_a_references_check_finds_a_time_by_the_index_of_any_column(
    tmp_path: Path, kind: str, day: str, twice: bool
) -> None:
    """A DATE has NUMERIC affinity, beside which SQLite uses no index of a TEXT. With two equalities
    and a key the statement is a JOIN."""
    module = (
        f"shape Trip:\n    id: Int\n    day: {kind}\n    trip_key = unique(id)\n\n"
        f"shape Season:\n    day: {kind}\n    season_key = unique(day)\n\n"
        'source trips: Trip = sqlite.table("trips")\n'
        'source seasons: Season = sqlite.table("seasons")\n\n'
        "relationship Within(trip: Trip, season: Season):\n    trip.day == season.day"
        f"{' and season.day == trip.day' * twice}\n\n"
        "check in_season:\n    from trips\n"
        "    ensure any(Within(trips, s) for s in seasons)\n"
    )
    entries = [
        sqlite.source_entry("trips", (("id", "Int", False), ("day", kind, False))),
        sqlite.source_entry("seasons", (("day", kind, False),)),
    ]
    root = sqlite.write(tmp_path / "p", module, sqlite.contract(*entries), "")
    checks, refused = _project_checks(root, "sqlite")
    assert refused == {} and checks["in_season"]["form"] == "references"
    assert (" LEFT JOIN " in checks["in_season"]["sql"]) == twice
    time = "" if kind == "Date" else " 10:00:00.000000"
    for child in ("TEXT", day):
        for parent in ("TEXT", day):
            with closing(sqlite3.connect(":memory:")) as database:
                database.execute(f"CREATE TABLE trips (id INTEGER, day {child})")
                database.execute(f"CREATE TABLE seasons (day {parent} UNIQUE)")
                days = [(f"2024-01-0{n}{time}",) for n in range(1, 6)]
                rows = [(n, value) for n, (value,) in enumerate(days)]
                database.executemany("INSERT INTO trips VALUES (?, ?)", rows)
                database.executemany("INSERT INTO seasons VALUES (?)", days[:3])
                assert database.execute(checks["in_season"]["sql"]).fetchall() == [(2,)]
                rows_sql = checks["in_season"]["rows_sql"]
                assert database.execute(rows_sql).fetchall() == rows[3:]
                plan = database.execute(f"EXPLAIN QUERY PLAN {rows_sql}").fetchall()
                assert any(BY_INDEX in step[3] for step in plan), plan


@pytest.mark.parametrize("keyed", [False, True])
@pytest.mark.parametrize("project", [False, True])
def test_a_references_check_reads_a_parent_without_an_index_once(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], project: bool, keyed: bool
) -> None:
    """For the test inside a NOT EXISTS SQLite makes no index, so 20,000 rows beside a parent of
    as many took 20 seconds. Where the parent declares a key among two fields, an index of that one
    finds its row: beside 6,000,000 parents an index of both took 26 seconds to make. No row without
    a match reads the parent again."""
    key = "    part_key = unique(size)\n" if keyed else ""
    module = (
        "shape Line:\n    id: Int\n    code: Text | None\n    size: Int | None\n\n"
        f"shape Part:\n    code: Text\n    size: Int\n{key}\n"
        'source lines: Line = sqlite.table("lines")\n'
        'source parts: Part = sqlite.table("parts")\n\n'
        "relationship OfPart(line: Line, part: Part):\n"
        "    line.code == part.code and line.size == part.size\n\n"
        "check has_part:\n    from lines\n"
        "    ensure code is None or any(OfPart(lines, p) for p in parts)\n"
    )
    if project:
        fields = {"id": "Int", "code": "Text?", "size": "Int?"}
        entries = [
            checked.source("sqlite", "main.pietto", "lines", fields),
            checked.source(
                "sqlite", "main.pietto", "parts", {"code": "Text", "size": "Int"}
            ),
        ]
        document = checked.contract("sqlite", *entries)
        root = checked.write(tmp_path / "p", {"main.pietto": module}, document)
        check = _project_checks(root, "sqlite")[0]["has_part"]
        count, rows = check["sql"], check["rows_sql"]
    else:
        path = _file(tmp_path, "sqlite", module)
        count, rows = _statements(capsys, path, "sqlite")["has_part"]
    # A cached EXPLAIN would show the plan of the parent before.
    with closing(sqlite3.connect(":memory:", cached_statements=0)) as database:
        # SQLite reads the word `TRUE` as a column so named, also one that no field has.
        database.execute(
            "CREATE TABLE lines (id INTEGER, code TEXT, size INTEGER, `true` DEFAULT 0)"
        )
        line = "INSERT INTO lines (id, code, size) VALUES (?, ?, ?)"
        lines = [("a", 1), ("A", 1), ("b", 1), ("c", 2), ("b", None), (None, 1)]
        database.executemany(line, [(n, *of) for n, of in enumerate(lines)])

        def fill(parent: str, parts: Sequence[tuple[str, int | None]]) -> None:
            database.execute("DROP TABLE IF EXISTS parts")
            database.execute(f"CREATE TABLE parts ({parent})")
            database.executemany("INSERT INTO parts VALUES (?, ?)", parts)

        def steps(sql: str) -> int:
            """How many hundreds of steps SQLite takes."""
            taken: list[None] = []
            database.set_progress_handler(lambda: taken.append(None), 100)
            database.execute(sql).fetchall()
            database.set_progress_handler(None, 0)
            return len(taken)

        broken = [("a", 1), ("a", 1), ("b", 2), ("c", None)]
        by_size = "code TEXT COLLATE NOCASE, size INTEGER PRIMARY KEY"
        # A key that the rows break changes nothing, nor does a NULL in it.
        for parent, parts in (
            ("code TEXT COLLATE NOCASE, size INTEGER", broken),
            (by_size, [("a", 1), ("b", 2), ("c", 3)]),
        ):
            fill(parent, parts)
            # No letter of another case, no pair of two rows and no NULL is a match.
            assert database.execute(count).fetchall() == [(4,)]
            assert {row[0] for row in database.execute(rows)} == {1, 2, 3, 4}
        plan = database.execute(f"EXPLAIN QUERY PLAN {rows}").fetchall()
        by_key = "SEARCH q USING INTEGER PRIMARY KEY"
        assert any(step[3].startswith(by_key) for step in plan) == keyed
        # 200 rows without a match beside 200 others of the same code: 40,000 pairs. The copy that
        # `sqlite_file` makes of a view has no types.
        database.executemany(line, [(n, "x", n) for n in range(200)])
        others = [("x", n) for n in range(200, 400)]
        for parent in (by_size, "code TEXT, size INTEGER", "code, size"):
            fill(parent, others)
            assert steps(count) < 200 and steps(rows) < 200, parent
        again = (
            "SELECT 1 FROM lines AS s WHERE NOT EXISTS "
            "(SELECT 1 FROM parts AS q WHERE q.code = s.code AND q.size = s.size)"
        )
        assert steps(again) > 2000


def _instant_reference(root: Path, target: str, *storages: dict[str, Any]) -> Any:
    """The check that each `at` of `lines` is a `p` of `prices`, over their two storages."""
    named = {"mysql": "mysql.table", "sqlite": "sqlite.table"}[target]
    module = (
        "shape Line:\n    id: Int\n    at: Instant | None\n    line_key = unique(id)\n\n"
        "shape Price:\n    p: Instant\n    price_key = unique(p)\n\n"
        f'source lines: Line = {named}("lines")\nsource prices: Price = {named}("prices")\n\n'
        "relationship Priced(line: Line, price: Price):\n    line.at == price.p\n\n"
        "check priced:\n    from lines\n"
        "    ensure at is None or any(Priced(lines, x) for x in prices)\n"
    )
    entries = [
        checked.source(target, "main.pietto", name, fields)
        for name, fields in (
            ("lines", {"id": "Int", "at": "Timestamp?"}),
            ("prices", {"p": "Timestamp"}),
        )
    ]
    for entry, storage in zip(entries, storages, strict=True):
        entry["fields"][-1]["representation"].update(
            storage=storage, domain={"kind": "instant"}
        )
    document = checked.contract(target, *entries)
    if target == "mysql":
        document["environment"].append(instants.ZONE)
    root = checked.write(root, {"main.pietto": module}, document)
    checks, refused = _project_checks(root, target)
    assert refused == {}
    assert checks["priced"]["form"] == "references"
    return checks["priced"]


@pytest.mark.parametrize("child", [0, 1])
@pytest.mark.parametrize("parent", [0, 1])
def test_a_references_check_compares_the_instants_of_two_sqlite_storages(
    tmp_path: Path, child: int, parent: int
) -> None:
    """One table keeps the text of a time and the other its microseconds since 1970. The
    parent's index finds it."""
    storages = instants.STORAGES["sqlite"]
    check = _instant_reference(tmp_path, "sqlite", storages[child], storages[parent])

    def kept(storage: int, text: str) -> object:
        time = datetime.fromisoformat(text)
        micros = (time - datetime(1970, 1, 1)) // timedelta(microseconds=1)
        return micros if storage else text

    times = (
        f"{_FIRST}.000000",
        _LAST,
        "1969-12-31 23:59:59.999999",
        "1970-01-01 00:00:00.000000",
        "2024-03-10 07:00:00.000001",
    )
    # Each one a microsecond beside a time that is there.
    absent = ("1969-12-31 23:59:59.999998", "2024-03-10 07:00:00.000002")
    for types in (("TEXT", "INTEGER"), ("DATETIME", "DATETIME")):
        with closing(sqlite3.connect(":memory:")) as database:
            database.execute(f"CREATE TABLE lines (id INTEGER, at {types[child]})")
            database.execute(f"CREATE TABLE prices (p {types[parent]} UNIQUE)")
            rows = [kept(child, time) for time in (*times, *absent)]
            database.executemany(
                "INSERT INTO lines VALUES (?, ?)", enumerate((*rows, None))
            )
            database.executemany(
                "INSERT INTO prices VALUES (?)", [(kept(parent, t),) for t in times]
            )
            assert database.execute(check["sql"]).fetchall() == [(2,)]
            rows_sql = check["rows_sql"]
            assert {row[0] for row in database.execute(rows_sql)} == {5, 6}
            plan = database.execute(f"EXPLAIN QUERY PLAN {rows_sql}").fetchall()
            assert any(BY_INDEX in step[3] for step in plan), plan


@pytest.mark.parametrize(
    ("child", "parent", "cast"),
    [
        (("my_timestamp", 6), ("my_timestamp", 6), False),
        (("my_datetime", 3), ("my_datetime", 3), False),
        (("my_datetime", 6), ("my_timestamp", 6), True),
        (("my_timestamp", 0), ("my_timestamp", 3), True),
        (("my_datetime", 0), ("my_datetime", 6), True),
    ],
)
def test_a_mysql_references_check_casts_the_times_of_two_storages(
    tmp_path: Path, child: tuple[str, int], parent: tuple[str, int], cast: bool
) -> None:
    """MySQL rounds the other side to the places of an indexed column and tests it no more, so
    12:00:00.4 was found among whole seconds."""
    storages = [
        {"kind": kind, "fractional_seconds": places} for kind, places in (child, parent)
    ]
    check = _instant_reference(tmp_path, "mysql", *storages)
    sides = ("`q`.`p`", "`s`.`at`")
    if cast:
        sides = (f"CAST({sides[0]} AS DATETIME(6))", f"CAST({sides[1]} AS DATETIME(6))")
    for statement in (check["sql"], check["rows_sql"]):
        assert f"WHERE {sides[0]} = {sides[1]})" in statement


@pytest.mark.parametrize("target", ["duckdb", "sqlite"])
def test_a_repeated_float_key_is_shown_with_one_zero(
    tmp_path: Path, target: str
) -> None:
    """The two zeros are one key; the row that the database takes first does not choose the
    sign."""
    # A SQLite column of REAL affinity keeps no sign of a zero.
    connector, column = {
        "duckdb": ("duckdb.arrow", "DOUBLE"),
        "sqlite": ("sqlite.table", ""),
    }[target]
    module = (
        "shape Item:\n    id: Int\n    price: Float | None\n    k = unique(price)\n\n"
        f'source items: Item = {connector}("items")\n'
    )
    entry = checked.source(
        target, "main.pietto", "items", {"id": "Int", "price": "Float?"}
    )
    document = checked.contract(target, entry)
    root = checked.write(tmp_path, {"main.pietto": module}, document)
    check = _project_checks(root, target)[0]["items.k"]
    query: Query
    if target == "sqlite":
        database: Any = sqlite3.connect(":memory:")
        query = lambda check, member: database.execute(check[member]).fetchall()  # noqa: E731
    else:
        database = pytest.importorskip("duckdb").connect()
        query = _duckdb_query(database)
    for zeros in ("-0.0", "0.0"), ("0.0", "-0.0"):
        database.execute("DROP TABLE IF EXISTS items")
        database.execute(f"CREATE TABLE items (id BIGINT, price {column})")
        for zero in zeros:
            database.execute(f"INSERT INTO items VALUES (1, CAST('{zero}' AS DOUBLE))")
        assert query(check, "sql") == [(1,)]
        assert str(query(check, "rows_sql")) == "[(0.0, 2)]"


@pytest.mark.parametrize("project", [False, True])
def test_a_repeated_value_that_is_no_float_is_shown_as_it_is_stored(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], project: bool
) -> None:
    """A SQLite table that is not STRICT keeps a text and a blob in a column of REAL."""
    module = (
        "shape Item:\n    price: Float | None\n    k = unique(price)\n\n"
        'source items: Item = sqlite.table("items")\n'
    )
    if project:
        entry = checked.source("sqlite", "main.pietto", "items", {"price": "Float?"})
        document = checked.contract("sqlite", entry)
        root = checked.write(tmp_path / "p", {"main.pietto": module}, document)
        check = _project_checks(root, "sqlite")[0]["items.k"]
        count, rows = check["sql"], check["rows_sql"]
    else:
        path = _file(tmp_path, "sqlite", module)
        count, rows = _statements(capsys, path, "sqlite")["items.k"]
    with closing(sqlite3.connect(":memory:")) as database:
        database.execute("CREATE TABLE items (price REAL)")
        prices = ["seven", "7 or so", b"7", 1.5, 0.0, 1e300, 2]
        database.executemany(
            "INSERT INTO items VALUES (?)", [(p,) for p in [*prices[:-1] * 2, 2, None]]
        )
        assert database.execute(count).fetchall() == [(6,)]
        found = database.execute(rows).fetchall()
    assert Counter(map(repr, found)) == Counter(repr((p, 2)) for p in prices[:-1])


SMALL = """type Small = Int ensure self < 9

shape Item:
    id: Int
    code: Text | None
    size: Small | None
    code_key = unique(code)

source items: Item = {connector}

table copies:
    from items
    select id

check positive:
    from items
    ensure id > 0
"""
ITEM = {"id": "Int", "code": "Text?", "size": "Int?"}


def _small(target: str) -> str:
    return SMALL.replace("{connector}", checked.CONNECTORS[target].format("items"))


def _project_emit(
    capsys: pytest.CaptureFixture[str], root: Path, target: str, *options: str
) -> tuple[int, str, str]:
    code = cli.main(
        ["emit-sql", "--project", str(root), "--dialect", target]
        + ["--emission-contract", "contract.json", *options]
    )
    out, err = capsys.readouterr()
    return code, out, err


def test_a_projects_rule_is_one_document_with_its_sources(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A fixed statement on one line, a condition that a second query tests and a lone `any(...)`,
    with the table and the columns of the contract; Python returns the bytes that the CLI prints."""
    root = checked.project(tmp_path, "postgres")
    name = "children.amount.domain"
    select = ["--module", "main.pietto", "--kind", "check", "--name"]
    code, out, err = _project_emit(capsys, root, "postgres", *select, name)
    assert (code, err) == (0, "")
    source = {
        "module": "main.pietto",
        "name": "children",
        "relation": {"namespace": "app", "name": "children"},
    }
    columns = ["id", "parent_code", "region", "parent_weight", "amount", "age"]
    outputs = [(column, column) for column in [*columns, "status"]]
    fields = ", ".join(
        f'"s"."{column}" AS "{field}"'
        for column, field in [*outputs, ("c_kind", "kind"), ("born", "born")]
    )
    tail = (
        'FROM "app"."children" AS "s" '
        'WHERE "s"."amount" IS NOT NULL AND ("s"."amount" > 10)'
    )
    assert json.loads(out) == {
        "format": "pietto.check-emission.v1",
        "mode": "project",
        "status": "VERIFIED",
        "dialect": "postgres",
        "owner": {"module": "main.pietto", "kind": "check", "name": name},
        "checks": [
            {
                "name": name,
                "kind": "domain",
                "form": None,
                "source": "children",
                "relation": source["relation"],
                "fields": ["amount"],
                "roles": [],
                "sql": f'SELECT COUNT(*) AS "violations" {tail}',
                "sources": [source],
                "rows_sql": f"SELECT {fields} {tail}",
                "rows_sources": [source],
            }
        ],
        "diagnostics": [],
    }
    for rule in (name, "children.age.type.Age", "covered", "heavy_parent"):
        _, out, _ = _project_emit(capsys, root, "postgres", *select, rule)
        emitted = compile_sql(
            root,
            module="main.pietto",
            kind="check",
            name=rule,
            dialect="postgres",
            emission_contract="contract.json",
        )
        assert (emitted.status, emitted.document) == ("VERIFIED", out.encode())
        (check,) = json.loads(out)["checks"]
        # A database plans `NOT EXISTS` as an anti join, and not under a COALESCE.
        alone = "NOT EXISTS (" in check["sql"]
        assert alone == (rule in ("covered", "heavy_parent"))
        assert ("NOT COALESCE(" in check["sql"]) == rule.endswith(".type.Age")
    parents = {
        "module": "a_parents.pietto",
        "name": "people",
        "relation": {"namespace": "app", "name": "parents"},
    }
    _, out, _ = _project_emit(capsys, root, "postgres", *select, "covered")
    assert json.loads(out)["checks"][0]["sources"] == [source, parents]


def test_the_rules_of_a_project_are_selected_by_module_kind_and_name(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """`--all` adds the declared checks of the root package to its tables; `--kind check` selects
    every rule of it, or those of a dependency's module that `--module` names."""
    library = _TreePackage(
        "vendor/base", "base", (("main.pietto", _small("mysql").encode()),)
    )
    app = _TreePackage(
        "app", "app", (("main.pietto", _small("mysql").encode()),), ("vendor/base",)
    )
    _write_package_tree(tmp_path, library, app)
    modules = ("app/main.pietto", "vendor/base/main.pietto")
    sizes = {"size": {"min": "0", "max": "9"}}
    document = checked.contract(
        "mysql",
        *(checked.source("mysql", at, "items", ITEM, sizes) for at in modules),
    )
    (tmp_path / "contract.json").write_text(json.dumps(document), encoding="utf-8")
    implied = [
        "items.id.not_null",
        "items.code.domain",
        "items.size.type.Small",
        "items.size.domain",
        "items.code_key",
    ]
    for options, found in (
        ([], [("app", "table", "copies"), ("app", "check", "positive")]),
        (["--kind", "table"], [("app", "table", "copies")]),
        (["--kind", "check"], [("app", "check", rule) for rule in implied]),
        (
            ["--kind", "check", "--module", modules[1]],
            [("vendor/base", "check", rule) for rule in implied],
        ),
        (["--name", "positive"], [("app", "check", "positive")]),
        (
            ["--name", "items.code_key", "--kind", "check"],
            [("app", "check", implied[-1])],
        ),
    ):
        code, out, err = _project_emit(
            capsys, tmp_path, "mysql", "--all", "--format", "json", *options
        )
        batch = json.loads(out)
        assert (code, err, batch["status"]) == (0, "", "VERIFIED"), batch
        if options[:2] == ["--kind", "check"] and "--name" not in options:
            found = [*found, (found[0][0], "check", "positive")]
        assert [
            (
                item["owner"]["module"].removesuffix("/main.pietto"),
                item["owner"]["kind"],
                item["owner"]["name"],
            )
            for item in batch["items"]
        ] == found
        for item in batch["items"]:
            select = [
                f"--{key}={item['owner'][key]}" for key in ("module", "kind", "name")
            ]
            _, single, _ = _project_emit(capsys, tmp_path, "mysql", *select)
            assert json.loads(single) == item["document"]
    for options, message in (
        (
            ["--module", modules[0], "--kind", "check", "--name", "items.none"],
            "app/main.pietto declares no check, table or query named by --name; its checks, tables and "
            "queries: copies, items.code.domain, items.code_key, items.id.not_null, "
            "items.size.domain, items.size.type.Small, positive.",
        ),
        (
            ["--module", modules[1], "--kind", "table", "--name", "copies"],
            None,
        ),
        # A dependency's tables have no SQL of their own, so none to rely on a rule.
        (["--module", modules[1], "--kind", "check", "--name", "copies"], None),
        (["--all", "--name", "items.code_key"], None),
    ):
        code, out, _ = _project_emit(capsys, tmp_path, "mysql", *options)
        failed = json.loads(out)
        (error,) = (failed.get("failure") or failed)["cli_errors"]
        assert (code, error["kind"]) == (2, "emission_selector")
        assert message is None or error["message"] == message


@pytest.mark.skipif(
    sys.platform not in ("linux", "win32"), reason="needs the batch writer"
)
def test_a_dbt_package_tests_a_dependencys_source_by_its_rules_and_not_its_checks(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    shared = _small("postgres") + "\nexport (source items)\n"
    library = _TreePackage("vendor/base", "base", (("main.pietto", shared.encode()),))
    main = """from "package:example/base/main.pietto" import source items

query ids:
    from items
    select id

check local:
    from items
    ensure id < 100
"""
    app = _TreePackage(
        "app", "app", (("main.pietto", main.encode()),), ("vendor/base",)
    )
    _write_package_tree(tmp_path, library, app)
    document = checked.contract(
        "postgres",
        checked.source(
            "postgres",
            "vendor/base/main.pietto",
            "items",
            ITEM,
            {"size": {"min": "0", "max": "9"}},
        ),
    )
    (tmp_path / "contract.json").write_text(json.dumps(document), encoding="utf-8")
    package = tmp_path / "dbt"
    arguments = ["export-dbt", "--project", str(tmp_path), "--prefix", "shop"]
    arguments += ["--emission-contract", "contract.json", "--data-tests"]
    code = cli.main([*arguments, "--output", str(package)])
    assert (code, capsys.readouterr().err) == (0, "")
    assert sorted(path.name for path in (package / "tests").iterdir()) == [
        f"shop__{rule}.sql"
        for rule in (
            "items.code.domain",
            "items.code_key",
            "items.id.not_null",
            "items.size.domain",
            "items.size.type.Small",
            "local",
        )
    ]


@pytest.mark.parametrize("target", checked.TARGETS)
def test_a_querys_name_selects_the_rules_that_its_sql_relies_on(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    """One document of the statements that the rules have alone, with the roles that they have for
    the query, and then of the collations that it relies on; a query that the target refuses is
    refused as it is without `--kind check`."""
    root = checked.relied(tmp_path, target)
    relies = checked.relies(target)
    names = re.findall(
        "^(query|table) (.*):$", (root / "main.pietto").read_text("utf-8"), re.M
    )
    emitted = compile_all_sql(
        root, kind="check", dialect=target, emission_contract="contract.json"
    )
    alone = {
        item["owner"]["name"]: item["document"]["checks"][0]
        for item in json.loads(emitted.document)["items"]
    }
    assert {rule for rules in relies.values() for rule in rules} <= set(alone)
    for kind, name in names:
        select = ["--module", "main.pietto", "--name", name, "--kind"]
        code, out, err = _project_emit(capsys, root, target, *select, "check")
        document = json.loads(out)
        every = ["--all", "--kind", "check", "--name", name, "--format", "json"]
        batch = json.loads(_project_emit(capsys, root, target, *every)[1])
        assert [(item["owner"], item["document"]) for item in batch["items"]] == [
            ({"module": "main.pietto", "kind": kind, "name": name}, document)
        ]
        own = _project_emit(capsys, root, target, *select, kind)
        if name not in relies:
            assert (code, out, err) == own
            assert (code, document["status"]) == (1, "BLOCKED")
            continue
        assert (code, err, own[0]) == (0, "", 0), out
        collated = document["checks"][len(relies[name]) :]
        assert document == {
            "format": "pietto.check-emission.v1",
            "mode": "project",
            "status": "VERIFIED",
            "dialect": target,
            "owner": {"module": "main.pietto", "kind": kind, "name": name},
            "checks": [
                alone[rule] | {"roles": roles} for rule, roles in relies[name].items()
            ]
            + collated,
            "diagnostics": [],
        }
        # The one Text that these queries compare, sort or group.
        roles = {
            "averages": ["group"],
            "through": ["group"],
            "again": ["group"],
            "regions": ["compare", "group"],
            "regions_with_none": ["compare", "group"],
        }
        declared = name in roles and target in ("postgres", "mysql")
        assert [
            (check["kind"], check["name"], check["fields"], check["roles"])
            for check in collated
        ] == [
            ("collation", "customers.region.collation", ["region"], roles.get(name))
        ] * declared
        if target == "postgres":
            for check in collated:
                assert unqualified(check["sql"]) == unqualified(check["rows_sql"]) == []
        select += ["check", "--format", "text"]
        code, out, err = _project_emit(capsys, root, target, *select)
        assert (code, err) == (0, "")
        headings = [line for line in out.splitlines() if line.startswith("-- module")]
        assert headings == ["-- module: data.pietto"] * (2 * len(document["checks"]))


@pytest.mark.parametrize("target", ["duckdb", "sqlite"])
def test_the_rules_that_a_query_relies_on_find_one_seeded_violation(
    tmp_path: Path, target: str
) -> None:
    """Each count is 0 while the declared facts hold, and 1 after one NULL or one second row."""
    root = checked.relied(tmp_path, target)
    engine: Any = sqlite3
    types = {"Int": "INTEGER", "Text": "TEXT", "Date": "TEXT", "Decimal": "INTEGER"}
    if target == "duckdb":
        engine = pytest.importorskip("duckdb")
        types = {"Int": "BIGINT", "Text": "VARCHAR", "Date": "DATE"}
        types["Decimal"] = "DECIMAL(6, 2)"
    seeded = set()
    for name, rules in checked.relies(target).items():
        emitted = compile_sql(
            root,
            module="main.pietto",
            kind="check",
            name=name,
            dialect=target,
            emission_contract="contract.json",
        )
        checks = json.loads(emitted.document)["checks"]
        assert [check["name"] for check in checks] == [*rules]
        for broken in (None, *rules):
            database = engine.connect(":memory:")
            for statement in checked.relied_tables(types):
                database.execute(statement)
            if broken is not None:
                database.execute(checked.breaking(broken))
                seeded.add(broken)
            query: Query = _duckdb_query(database)
            if target == "sqlite":
                query = lambda check, member: database.execute(check[member]).fetchall()  # noqa: B023, E731
            counts = {check["name"]: query(check, "sql") for check in checks}
            for rule, count in counts.items():
                expected = int(rule == broken)
                assert count == [(expected,)], (name, broken, rule)
                (check,) = [check for check in checks if check["name"] == rule]
                assert len(query(check, "rows_sql")) == expected
    assert len(seeded) == (11 if target == "duckdb" else 12)


def test_a_file_selects_the_rules_that_a_query_relies_on(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """As in a project, but for the file's own document; a query that the target refuses is
    refused, and does not stop another."""
    text = checked.relied_file('{{target}}.table("{}")')
    path = _file(tmp_path, "postgres", text)
    code, out, _ = _emit(capsys, path, "postgres", "--format", "json")
    alone = {check["name"]: check for check in json.loads(out)["checks"]}
    assert code == 0
    # A file's proofs are those of each relation that the query reads, all its outputs included.
    for name, rules in checked.relies_in_file().items():
        code, out, err = _emit(
            capsys, path, "postgres", "--name", name, "--format", "json"
        )
        document = json.loads(out)
        kind = "table" if name in ("averages", "facts", "kept_bills") else "query"
        assert (code, err) == (0, "")
        assert document["owner"] == {"module": str(path), "kind": kind, "name": name}
        assert document["checks"] == [
            alone[rule] | {"roles": roles} for rule, roles in rules.items()
        ]
        code, out, err = _emit(capsys, path, "postgres", "--name", name)
        assert (code, err) == (0, "")
        assert [line for line in out.splitlines() if line.startswith("--")] == [
            f"-- {alone[rule]['kind']} {rule}{rows}"
            for rule in rules
            for rows in ("", " rows")
        ]

    path = _file(tmp_path, "mysql", text)
    code, out, err = _emit(capsys, path, "mysql", "--name", "plain")
    assert (code, err) == (0, "")
    assert "orders.id.not_null" in out
    code, out, err = _emit(capsys, path, "mysql", "--name", "first_amount")
    assert (code, out) == (1, "")
    assert err.endswith(
        "MySQL SQL emission is not implemented for RelationIR: first_amount. MySQL has no "
        "ordered first or last yet; emit with --dialect postgres\n"
    )


def test_min_and_max_windows_rely_on_no_key(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Rows that tie share a `min` or `max` over the default frame, whatever MySQL's SQL does to read
    many of them at once: a table without the key, or a view, gives the same rows."""
    calls = ["max(items.size)", "min(items.size)", "max(items.id)"]
    windows = {
        "one": ["order by items.id"] * 3,
        "three": [
            "order by items.id",
            "order by items.id desc",
            "order by items.size, items.id",
        ],
    }
    text = (
        "shape Item:\n    id: Int\n    size: Int | None\n    item_key = unique(id)\n\n"
        'source items: Item = mysql.table("app.items")\n'
        'source others: Item = mysql.table("app.others")\n'
    )
    joined = "    inner join others on others.id == items.size\n"
    queries = {
        f"{name}{suffix}": (join, orders)
        for name, orders in windows.items()
        for suffix, join in (("", ""), ("_joined", joined))
    }
    for name, (join, orders) in queries.items():
        text += f"\nquery {name}:\n    from items\n{join}    select:\n" + "".join(
            f"        v{n} = {call} window({order})\n"
            for n, (call, order) in enumerate(zip(calls, orders, strict=True))
        )
    fields = {"id": "Int", "size": "Int?"}
    sources = [
        checked.source("mysql", "main.pietto", table, fields)
        for table in ("items", "others")
    ]
    root = checked.write(
        tmp_path / "project",
        {"main.pietto": text},
        checked.contract("mysql", *sources),
    )
    path = _file(tmp_path, "mysql", text)
    for name in queries:
        shown = _emit(capsys, path, "mysql", "--name", name, "--format", "json")
        select = ["--module", "main.pietto", "--name", name, "--kind", "check"]
        for code, out, err in (shown, _project_emit(capsys, root, "mysql", *select)):
            assert (code, err) == (0, ""), out
            assert "unique" not in {
                check["kind"] for check in json.loads(out)["checks"]
            }


def test_a_rule_that_a_project_cannot_state_leaves_the_others(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A key without an equality is BLOCKED at its declaration, and a type's `ensure` that reads more
    than its value blocks the rules of that type alone, among the rules of one analysis."""
    text = _small("postgres").replace("code: Text | None", "code: Json | None")
    text = text.replace(
        "source items",
        "    sized = check(size is None or size > id)\n\nsource items",
        1,
    )
    root = checked.write(
        tmp_path,
        {"main.pietto": text},
        checked.contract(
            "postgres",
            checked.source(
                "postgres", "main.pietto", "items", ITEM | {"code": "Json?"}
            ),
        ),
    )
    options = ["--all", "--kind", "check", "--output", str(tmp_path / "out")]
    code, out, err = _project_emit(capsys, root, "postgres", *options)
    batch = json.loads(out)
    assert (code, err, batch["status"]) == (1, "", "BLOCKED")
    assert not (tmp_path / "out").exists()
    assert {
        item["owner"]["name"]: [
            (blocker["code"], blocker["subject"]["detail"], blocker["location"]["line"])
            for blocker in item["document"].get("blockers", [])
        ]
        for item in batch["items"]
    } == {
        "items.id.not_null": [],
        "items.size.type.Small": [],
        "items.code_key": [("PIE-B1003", "check_condition_not_admitted", 7)],
        "items.sized": [],
        "positive": [],
    }
    code, out, err = _project_emit(
        capsys,
        root,
        "postgres",
        *["--module", "main.pietto", "--kind", "check", "--name", "items.code_key"],
        *["--format", "text"],
    )
    assert (code, out) == (1, "")
    assert (
        "PIE-B1003" in err and "check_condition_not_admitted (main.pietto:7:5)" in err
    )

    wrong = "type Small = Int ensure self < LIMIT and other > 1"
    (root / "main.pietto").write_text(
        text.replace("type Small = Int ensure self < 9", wrong).replace("LIMIT", "9"),
        encoding="utf-8",
    )
    code, out, _ = _project_emit(capsys, root, "postgres", "--all", "--kind", "check")
    blocked = {
        item["owner"]["name"]: [
            found["code"] for found in item["document"].get("diagnostics", [])
        ]
        for item in json.loads(out)["items"]
        if item["document"]["status"] != "VERIFIED"
    }
    assert (code, blocked) == (
        1,
        {"items.code_key": [], "items.size.type.Small": ["PIE-S2102"]},
    )


AGES = {
    "main.pietto": """from "b.pietto" import type Age as Grown

type Age = Grown:
    ensure self < 200

shape Item:
    id: Int
    age: Age | None

source items: Item = {connector}
""",
    # `Between` has an `ensure` too, and `b.pietto` declares an `Age` of its own.
    "b.pietto": """from "c.pietto" import type Age as Between

export type Age

type Age = Between:
    ensure self >= 18
""",
    "c.pietto": """export type Age

type Age = Int:
    ensure self != 99
""",
}


@pytest.mark.parametrize("target", checked.TARGETS)
def test_aliases_of_one_name_from_three_modules_are_three_rules(
    tmp_path: Path, target: str
) -> None:
    connector = checked.CONNECTORS[target].format("items")
    root = checked.write(
        tmp_path,
        {name: text.replace("{connector}", connector) for name, text in AGES.items()},
        checked.contract(
            target,
            checked.source(
                target, "main.pietto", "items", {"id": "Int", "age": "Int?"}
            ),
        ),
    )
    checks, refused = _project_checks(root, target)
    assert refused == {}
    limits = {"": "200", ".2": "18", ".3": "99"}
    # Any column of a SQLite table can hold a value of another type.
    ids, ages = (
        (["items.id.domain"], ["items.age.domain"]) if target == "sqlite" else ([], [])
    )
    ages = [f"items.age.type.Age{number}" for number in limits] + ages
    assert [*checks] == ["items.id.not_null", *ids, *ages]
    for number, limit in limits.items():
        emitted = compile_sql(
            root,
            module="main.pietto",
            kind="check",
            name=f"items.age.type.Age{number}",
            dialect=target,
            emission_contract="contract.json",
        )
        (check,) = json.loads(emitted.document)["checks"]
        assert check == checks[check["name"]]
        found = [value for value in limits.values() if value in check["sql"]]
        assert found == [limit]


@pytest.mark.parametrize("target", checked.TARGETS)
def test_a_fixed_rule_needs_no_promise_about_the_rows(
    tmp_path: Path, target: str
) -> None:
    """What a contract promises of its rows with `row_domain_matches` is what the fixed rules test,
    so they are the same without it, or with the value false; a rule that relies on it is refused,
    and so is each rule of a source that may be no plain relation. A rule that reads no source has
    its SQL in any case."""
    whole, refused = _project_checks(checked.project(tmp_path, target), target)
    path = tmp_path / "contract.json"
    contract = json.loads(path.read_text(encoding="utf-8"))
    fixed = {
        name: check
        for name, check in whole.items()
        if check["kind"] in ("not_null", "unique", "domain")
        or check["form"] == "references"
    }
    unread = {name: check for name, check in whole.items() if not check["sources"]}
    fixed |= unread
    relying = {*whole, *refused} - set(fixed)
    for value, dropped, left, detail in (
        ([], "row_domain_matches", fixed, "row_domain_premise_missing"),
        ([False], "row_domain_matches", fixed, "row_domain_premise_missing"),
        ([], "read_only_object", unread, "read_only_premise_missing"),
    ):
        for source in contract["sources"]:
            source["premises"] = [
                {"key": key, "scope": "source", "value": held}
                for key in ("row_domain_matches", "read_only_object")
                for held in (value if key == dropped else [True])
            ]
        path.write_text(json.dumps(contract), encoding="utf-8")
        checks, refused = _project_checks(tmp_path, target)
        assert checks == left
        assert set(refused) >= relying
        assert detail in set(refused.values())


def test_each_refused_rule_of_a_batch_is_named_in_text(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The rules that two sources of one shape imply are refused at one place, the shape."""
    module = "shape Item:\n    id: Int\n    note: Json\n\n" + "\n".join(
        f'source {name}: Item = duckdb.arrow("{name}")\n' for name in ("old", "new")
    )
    fields = {"id": "Int", "note": "Json"}
    sources = (
        checked.source("duckdb", "main.pietto", name, fields) for name in ("old", "new")
    )
    root = checked.write(
        tmp_path, {"main.pietto": module}, checked.contract("duckdb", *sources)
    )
    options = ("--all", "--kind", "check", "--format", "text")
    code, out, err = _project_emit(capsys, root, "duckdb", *options)
    assert (code, out.count("-- not_null ")) == (1, 8)
    old, new = (
        f"-- domain {name}.note.domain\n-- module: main.pietto\n"
        for name in ("old", "new")
    )
    before, _, first = err.partition(old)
    first, _, second = first.partition(new)
    assert (before, first) == ("", second)
    assert "check_condition_not_admitted (main.pietto:3:5)" in first


def test_each_selected_query_with_a_refused_rule_is_named_in_text(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The statement of a rule computes and needs a premise that the query itself does not."""
    names = ("main.pietto", "other.pietto")
    sources = [
        checked.source("postgres", name, "items", {"id": "Int"}) for name in names
    ]
    module = """shape Item:
    id: Int

source items: Item = postgres.table("items")

query picks:
    from items
    select id
"""
    document = checked.contract("postgres", *sources)
    document["environment"] = [
        item
        for item in document["environment"]
        if item["key"] != "operator_environment"
    ]
    root = checked.write(tmp_path, dict.fromkeys(names, module), document)
    options = ("--all", "--name", "picks", "--format", "text", "--kind")
    assert _project_emit(capsys, root, "postgres", *options, "query")[0] == 0
    code, out, err = _project_emit(capsys, root, "postgres", *options, "check")
    assert (code, out) == (1, "")
    refused = err.split("-- query picks\n")
    assert refused[0] == ""
    for name, text in zip(names, refused[1:], strict=True):
        assert text.startswith(f"-- module: {name}\n")
        assert f"operator_environment_premise_missing ({name}:2:5)" in text


def test_a_projects_rule_as_text_names_its_module_and_its_sources(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    root = checked.project(tmp_path, "duckdb")
    select = ["--module", "main.pietto", "--kind", "check", "--name", "covered"]
    path = tmp_path / "covered.json"
    code, out, err = _project_emit(
        capsys, root, "duckdb", *select, "--format", "text", "--output", str(path)
    )
    assert (code, err) == (0, "")
    (check,) = json.loads(path.read_text(encoding="utf-8"))["checks"]
    assert "pietto_arrow_1" in check["sql"]
    sources = """-- module: main.pietto
-- source: main.pietto children (arrow.children)
-- source: a_parents.pietto people (arrow.parents)
"""
    assert out == (
        f"-- check covered\n{sources}{check['sql']};\n\n"
        f"-- check covered rows\n{sources}{check['rows_sql']};\n\n"
    )


@pytest.mark.parametrize("digits", [((65, 30), (36, 0)), ((65, 0), (65, 30))])
def test_a_coverage_of_two_decimals_that_no_mysql_type_holds_names_its_cause(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    digits: tuple[tuple[int, int], tuple[int, int]],
) -> None:
    select = ["--module", "main.pietto", "--kind", "check", "--name", "rated"]
    for target in ("mysql", "postgres"):
        root = checked.keys(tmp_path / target, target, digits)
        code, out, err = _project_emit(
            capsys, root, target, *select, "--format", "text"
        )
        if target == "postgres":
            assert (code, err) == (0, "")
            continue
        assert (code, out) == (1, "")
        assert "check_condition_not_admitted" in err
        assert "no MySQL type holds both" in err


@pytest.mark.parametrize(("target", "quote"), [("postgres", '"'), ("mysql", "`")])
def test_a_servers_count_reads_what_its_rule_names_and_a_column_to_count_by(
    tmp_path: Path, target: str, quote: str
) -> None:
    """The columns that the count of each rule needs in the database, as docs/execution.md says."""
    connector = checked.CONNECTORS[target].format("items")
    text = f"""type Small = Int ensure self < 9

shape Item:
    id: Int
    size: Small | None
    price: Int
    item_id = unique(id)
    sound = check(id > 0)

source items: Item = {connector}

table others:
    from items
    select id

check whole:
    from items
    ensure id > 0

check chosen:
    from items
    select id
    ensure id > 0

check grouped:
    from items
    group by id
    ensure count() < 2

check filtered:
    from items
    where id > 1
    select id
    ensure id > 0

check filtered_groups:
    from items
    where id > 1
    group by id
    ensure count() < 2

check named:
    from items
    let twice = id + id
    select id
    ensure twice > 0

check asked:
    from items
    select id
    ensure any(o.id == items.id for o in items)

check joined:
    from items
    inner join others on items.id == others.id
    select id = items.id
    ensure items.id > 0
"""
    fields = {"id": "Int", "size": "Int?", "price": "Int"}
    root = checked.write(
        tmp_path,
        {"main.pietto": text},
        checked.contract(
            target, checked.source(target, "main.pietto", "items", fields)
        ),
    )
    found, refused = _project_checks(root, target)
    assert not refused
    read = {
        name: {field for field in fields if f"{quote}{field}{quote}" in check["sql"]}
        for name, check in found.items()
    }
    one = {"id"}
    assert read == {
        "items.id.not_null": one,
        "items.price.not_null": {"price"},
        "items.size.type.Small": {"id", "size"},
        "items.item_id": one,
        "items.sound": one,
        "whole": one,
        "chosen": one,
        "grouped": one,
        "filtered": one,
        "filtered_groups": one,
        "named": one,
        "asked": one,
        "joined": one,
    }


REPLAY = Path(__file__).parent / "fixtures/checks/check_replay_v1.json"


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_the_saved_server_rows_are_those_of_the_oracle(
    tmp_path: Path, target: str
) -> None:
    """The count and the rows that the pinned server returned for each fixed statement of the two
    fixture projects: the statement is still the one that ran, and the rows are the oracle's."""
    saved = json.loads(REPLAY.read_text(encoding="utf-8"))[target]
    model, refused = _project_checks(
        checked.project(tmp_path / "model", target), target
    )
    assert refused == {}
    domains, _ = _project_checks(checked.domains(tmp_path / "domains", target), target)
    fixed = [
        name
        for name, check in model.items()
        if check["kind"] in ("not_null", "unique", "domain")
        or check["form"] == "references"
    ]
    assert [entry["name"] for entry in saved["model"]] == fixed
    data = oracle.tables(saved["seed"])
    assert saved["tables"] == data
    expected = checked.violations(target, data)
    tables = checked.domain_tables(target)
    entries = {entry["name"]: entry for entry in saved["model"] + saved["domains"]}
    ran = {name: model[name] for name in fixed} | {
        name: check for name, check in domains.items() if check["kind"] == "domain"
    }
    assert set(entries) == set(ran)
    for name, check in ran.items():
        for member in ("sql", "rows_sql"):
            digest = hashlib.sha256(check[member].encode()).hexdigest()
            assert entries[name][f"{member}_sha256"] == digest, f"{name}: {member}"
    assert (
        oracle.differences(
            [model[name] for name in fixed],
            {name: expected[name] for name in fixed},
            lambda check, member: [
                tuple(row)
                for row in (
                    [[entries[check["name"]]["count"]]]
                    if member == "sql"
                    else entries[check["name"]]["rows"]
                )
            ],
        )
        == []
    )
    for table, (_, outside) in tables.items():
        entry = entries[f"{table}.value.domain"]
        assert entry["count"] == len(outside), table
        assert {row[0] for row in entry["rows"]} == outside, table
    # A key of a hash join that does not hold a value of the other side is no match.
    keys, _ = _project_checks(checked.keys(tmp_path / "keys", target), target)
    rated = keys["rated"]
    for member in ("sql", "rows_sql"):
        digest = hashlib.sha256(rated[member].encode()).hexdigest()
        assert saved["keys"][f"{member}_sha256"] == digest, f"rated: {member}"
    assert saved["keys"]["count"] == len(checked.UNRATED)
    assert {row[0] for row in saved["keys"]["rows"]} == checked.UNRATED


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_a_char_beside_a_varchar_has_the_saved_rows_of_their_values(
    tmp_path: Path, target: str
) -> None:
    """A `char(n)` has no space at its end and a `varchar` those that were stored, so `ab ` of the
    one is no `ab` of the other; PostgreSQL compares the two columns themselves as equal."""
    saved = json.loads(REPLAY.read_text(encoding="utf-8"))[target]["chars"]
    checks, refused = _project_checks(checked.chars(tmp_path, target), target)
    assert refused == {}
    labels = [code.rstrip(" ") for code in checked.CODES["labels"]]
    prints = checked.CODES["prints"]
    expected = {
        "labels.label_key": [[c, n] for c, n in Counter(labels).items() if n > 1],
        "printed": [[code] for code in labels if code not in prints],
        "labelled": [[code] for code in prints if code not in labels],
    }
    assert {entry["name"] for entry in saved["rules"]} == set(expected)
    for entry in saved["rules"]:
        name = entry["name"]
        for member in ("sql", "rows_sql"):
            digest = hashlib.sha256(checks[name][member].encode()).hexdigest()
            assert entry[f"{member}_sha256"] == digest, f"{name}: {member}"
        assert entry["count"] == len(expected[name]) > 0, name
        assert sorted(entry["rows"]) == sorted(expected[name]), name
